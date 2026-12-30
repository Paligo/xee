use anyhow::{Context, Result};
use iri_string::types::{IriAbsoluteStr, IriReferenceString, IriString};
use std::path::{Path, PathBuf};

use xee_xpath::{context, Documents, Queries, Query};
use xee_xpath_load::{convert_string, ContextLoadable};

use crate::catalog::LoadContext;
use crate::metadata::Metadata;
use crate::paths::Mode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Source {
    pub(crate) metadata: Metadata,
    // note that in a collection source the role can be ommitted, so
    // we may need to define this differently
    pub(crate) role: SourceRole,
    pub(crate) content: SourceContent,
    // this can be optional at least in XSLT mode
    pub(crate) validation: Option<Validation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SourceContent {
    // load from file
    Path(PathBuf),
    // load from directly included content (XSLT only)
    Content(String),
    // execute string as xpath expression, should result in singleton (XSLT only)
    Select(String),
    // content and then select xpath expression
    ContentAndSelect(String, String),
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Validation {
    Strict,
    Lax,
    Skip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SourceRole {
    Context,
    Var(String),                       // only in XPath
    ContextAndDoc(IriReferenceString), // context & doc combined
}

impl Source {
    pub(crate) fn node(
        &self,
        base_dir: &Path,
        documents: &mut Documents,
        base_uri: Option<&IriAbsoluteStr>,
    ) -> Result<xot::Node> {
        let uri: Option<IriString> = match &self.role {
            SourceRole::ContextAndDoc(uri) => {
                let base = base_uri.context("Cannot resolve source URI without a base URI")?;
                Some(uri.resolve_against(base).into())
            }
            _ => None,
        };

        // Loading the environment and requesting its context item can both
        // visit this source. Cache the document by URI, then select within it.
        let cached = uri
            .as_ref()
            .and_then(|uri| documents.documents().borrow().get_node_by_uri(uri));
        let mut load = |xml: &str| -> Result<xot::Node> {
            let documents_ref = documents.documents().clone();
            let handle =
                documents_ref
                    .borrow_mut()
                    .add_string(documents.xot_mut(), uri.as_deref(), xml)?;
            documents
                .document_node(handle)
                .context("Missing source document")
        };
        let root = match (&self.content, cached) {
            (SourceContent::Select(_), _) => None,
            (_, Some(root)) => Some(root),
            (SourceContent::Path(path), None) => {
                Some(load(&std::fs::read_to_string(base_dir.join(path))?)?)
            }
            (SourceContent::Content(xml) | SourceContent::ContentAndSelect(xml, _), None) => {
                Some(load(xml)?)
            }
        };
        match &self.content {
            SourceContent::ContentAndSelect(_, select) | SourceContent::Select(select) => {
                let query = Queries::default().one(select, |_, item| Ok(item.to_node()?))?;
                Ok(query.execute_build_context(documents, |builder| {
                    if let Some(root) = root {
                        builder.context_node(root);
                    }
                })?)
            }
            _ => root.context("No source document"),
        }
    }
}

pub(crate) struct Sources {
    pub(crate) sources: Vec<Source>,
}

impl ContextLoadable<LoadContext> for Sources {
    fn static_context_builder(context: &LoadContext) -> context::StaticContextBuilder<'_> {
        let mut builder = context::StaticContextBuilder::default();
        builder.default_element_namespace(context.catalog_ns);
        builder
    }

    fn load_with_context(queries: &Queries, context: &LoadContext) -> Result<impl Query<Self>> {
        let file_query = queries.option("@file/string()", convert_string)?;
        let xpath_content_query = queries.one("content/string()", convert_string)?;
        let role_query = queries.option("@role/string()", convert_string)?;
        let uri_query = queries.option("@uri/string()", convert_string)?;
        let metadata_query = Metadata::load_with_context(queries, context)?;

        let xslt_select_query = queries.option("@select/string()", convert_string)?;
        let xslt_content_query = queries.option("content/string()", convert_string)?;
        let sources_query = queries.many("source", move |documents, item| {
            let content = if let Some(file) = file_query.execute(documents, item)? {
                SourceContent::Path(PathBuf::from(file))
            } else {
                // HACK: we'd prefer to avoid mode dependence in the
                // code, but unfortunately source is parsed differently
                // based on the mode and this is the easiest way
                match context.mode {
                    Mode::XPath => {
                        // if we're in xpath mode, we take the content inside as an xpath expression
                        let s = xpath_content_query.execute(documents, item)?;
                        SourceContent::Content(s)
                    }
                    Mode::Xslt => {
                        // we can get content from the content element
                        let content = xslt_content_query.execute(documents, item)?;
                        let select = xslt_select_query.execute(documents, item)?;
                        match (content, select) {
                            (Some(content), Some(select)) => {
                                SourceContent::ContentAndSelect(content, select)
                            }
                            (Some(content), None) => SourceContent::Content(content),
                            // we cannot execute the select xpath expression here, we do it later
                            (None, Some(select)) => SourceContent::Select(select),
                            (None, None) => panic!("Must have content or select"),
                        }
                    }
                }
            };
            let role = role_query.execute(documents, item)?;
            let uri = uri_query.execute(documents, item)?;

            let uri: Option<IriReferenceString> = if let Some(uri) = uri {
                Some(uri.try_into().unwrap())
            } else {
                // HACK: this is a weird hack. if there's no uri attribute
                // then we wildly turn the path into the URI.
                // This is required for a few tests that depend on
                // the environment works-mod for instance,
                // which even it doesn't have a URI attribute in its
                // source, still seems fn-document-uri-20 to result in
                // a document with works-mod in its URI
                match &content {
                    // if there is no uri attribute, use the file attribute as the url
                    SourceContent::Path(path) => {
                        let uri = path.to_string_lossy().to_string();
                        Some(uri.try_into().unwrap())
                    }
                    SourceContent::Content(_)
                    | SourceContent::Select(_)
                    | SourceContent::ContentAndSelect(_, _) => None,
                }
            };

            let metadata = metadata_query.execute(documents, item)?;

            let source = if let Some(role) = role {
                if role == "." {
                    // it's possible to have a uri and a . role
                    // at the same time
                    if let Some(uri) = uri {
                        Source {
                            metadata: metadata.clone(),
                            role: SourceRole::ContextAndDoc(uri),
                            content: content.clone(),
                            validation: None,
                        }
                    } else {
                        Source {
                            metadata: metadata.clone(),
                            role: SourceRole::Context,
                            content: content.clone(),
                            validation: None,
                        }
                    }
                } else {
                    Source {
                        metadata: metadata.clone(),
                        role: SourceRole::Var(role),
                        content: content.clone(),
                        validation: None,
                    }
                }
            } else if let Some(uri) = uri {
                Source {
                    metadata: metadata.clone(),
                    role: SourceRole::ContextAndDoc(uri),
                    content: content.clone(),
                    validation: None,
                }
            } else {
                Source {
                    metadata: metadata.clone(),
                    role: SourceRole::Context,
                    content: content.clone(),
                    validation: None,
                }
            };

            Ok(source)
        })?;

        let all_sources_query = queries.one(".", move |documents, item| {
            let sources = sources_query.execute(documents, item)?;
            Ok(Sources { sources })
        })?;
        Ok(all_sources_query)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::XsltLanguage;

    #[test]
    fn inline_source_selects_one_node_from_the_document() {
        let xml = r#"
<environment xmlns="http://www.w3.org/2012/10/xslt-test-catalog">
  <source role="." uri="input.xml" select="/doc">
    <content><![CDATA[<doc> abc </doc>]]></content>
  </source>
</environment>"#;
        let context = LoadContext::new::<XsltLanguage>(PathBuf::new());
        let sources = Sources::load_from_xml_with_context(xml, &context).unwrap();
        let source = &sources.sources[0];
        let mut documents = Documents::new();
        let base = Some(IriAbsoluteStr::new("https://example.com/").unwrap());
        let node = source.node(Path::new(""), &mut documents, base).unwrap();
        assert_eq!(documents.xot().to_string(node).unwrap(), "<doc> abc </doc>");
        // Loading the context item after loading the source must reuse the node.
        assert_eq!(
            source.node(Path::new(""), &mut documents, base).unwrap(),
            node
        );
    }

    #[test]
    fn source_selection_requires_exactly_one_node() {
        let xml = r#"
<environment xmlns="http://www.w3.org/2012/10/xslt-test-catalog">
  <source select="/missing"><content>&lt;doc/&gt;</content></source>
  <source select="/doc/*"><content>&lt;doc&gt;&lt;a/&gt;&lt;b/&gt;&lt;/doc&gt;</content></source>
  <source select="1"/>
</environment>"#;
        let context = LoadContext::new::<XsltLanguage>(PathBuf::new());
        let sources = Sources::load_from_xml_with_context(xml, &context).unwrap();
        assert_eq!(sources.sources.len(), 3);
        for source in sources.sources {
            assert!(source
                .node(Path::new(""), &mut Documents::new(), None)
                .is_err());
        }
    }
}
