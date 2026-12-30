use xee_interpreter::{
    context::{StaticContext, Variables},
    error::Error,
};
use xee_name::Name;
use xee_xslt_compiler::{evaluate, parse};
use xot::Xot;

// Based on Michael Kay's W3C XSLT variable-2301. Check the focus as well as the parameter.
#[test]
fn template_in_global_variable_sees_initial_focus_and_globals() {
    let mut xot = Xot::new();
    let result = evaluate(
        &mut xot,
        "<doc>value</doc>",
        r#"<xsl:stylesheet version="3.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
            <xsl:param name="p" select="'default'"/>
            <xsl:variable name="v"><xsl:call-template name="read"/></xsl:variable>
            <xsl:template name="read">
                <xsl:value-of select="concat($p, ':', position(), '/', last(), '=', .)"/>
            </xsl:template>
            <xsl:template match="/"><out><xsl:value-of select="$v"/></out></xsl:template>
        </xsl:stylesheet>"#,
    )
    .unwrap();
    let out = result.one().unwrap().to_node().unwrap();
    assert_eq!(xot.to_string(out).unwrap(), "<out>default:1/1=value</out>");
}

// Based on Michael Kay's W3C XSLT copy-4308. Preserve an absent context item.
#[test]
fn template_in_global_variable_preserves_absent_focus() {
    let mut xot = Xot::new();
    let program = parse(
        StaticContext::default(),
        r#"<xsl:stylesheet version="3.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
            <xsl:variable name="v"><xsl:call-template name="copy"/></xsl:variable>
            <xsl:template name="copy"><xsl:copy/></xsl:template>
            <xsl:template name="start"><xsl:sequence select="$v"/></xsl:template>
        </xsl:stylesheet>"#,
    )
    .unwrap();
    let builder = program.dynamic_context_builder();
    let context = builder.build();
    let result =
        program
            .runnable(&context)
            .call_named_template(&mut xot, &Name::name("start"), None);
    assert!(matches!(result.unwrap_err().error, Error::XTTE0945));
}

// Isolate the global try/catch call in Abel Braaksma's W3C error-0640m from circularity.
#[test]
fn catch_in_global_default_sees_globals_without_initial_focus() {
    let mut xot = Xot::new();
    let program = parse(
        StaticContext::default(),
        r#"<xsl:stylesheet version="3.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
            <xsl:param name="fallback" select="'default'"/>
            <xsl:param name="v">
                <xsl:try select="error()"><xsl:catch select="$fallback"/></xsl:try>
            </xsl:param>
            <xsl:template name="start"><out><xsl:value-of select="$v"/></out></xsl:template>
        </xsl:stylesheet>"#,
    )
    .unwrap();
    let mut builder = program.dynamic_context_builder();
    let mut variables = Variables::new();
    variables.insert(Name::name("fallback"), "handled".into());
    builder.variables(variables);
    let context = builder.build();
    let result = program
        .runnable(&context)
        .call_named_template(&mut xot, &Name::name("start"), None)
        .unwrap();
    let out = result.one().unwrap().to_node().unwrap();
    assert_eq!(xot.to_string(out).unwrap(), "<out>handled</out>");
}
