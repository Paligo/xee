use xee_interpreter::error::Error;
use xee_xslt_compiler::evaluate;
use xot::Xot;

#[test]
fn attribute_predicates_use_attribute_positions() {
    // W3C match-098 and bug-5201 (Michael Kay). The source element has
    // two attributes and one child, so last() must be 2.
    for (pattern, expected) in [
        ("@*[1]", "<out><hit/><miss/></out>"),
        (
            "document-node()/child::*/attribute()[1 to 1]",
            "<out><hit/><miss/></out>",
        ),
        ("attribute()[last()]", "<out><miss/><hit/></out>"),
    ] {
        let xslt = format!(
            r#"<xsl:transform xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="3.0">
                <xsl:template match="/"><out><xsl:apply-templates select="doc/@*"/></out></xsl:template>
                <xsl:template match="{pattern}" priority="2"><hit/></xsl:template>
                <xsl:template match="@*" priority="1"><miss/></xsl:template>
            </xsl:transform>"#
        );
        let mut xot = Xot::new();
        let output = evaluate(&mut xot, "<doc a='1' b='2'><child/></doc>", &xslt).unwrap();
        let root = output.iter().next().unwrap().to_node().unwrap();
        assert_eq!(xot.to_string(root).unwrap(), expected, "{pattern}");
    }
}

#[test]
fn unsupported_patterns_return_errors_before_dispatch() {
    // The doc() root in W3C match-071 (Michael Kay) previously reached
    // an unimplemented matcher once the parser accepted the call.
    for pattern in [
        "doc('x')",
        "doc('x')//p",
        "id('missing')",
        "$v",
        "(a | id('x'))[1]",
        "a intersect doc('x')",
        "schema-element(p)[1]",
        "document-node(schema-element(p))",
        "schema-attribute(id)[1]",
    ] {
        let xslt = format!(
            r#"<xsl:transform xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="3.0">
                <xsl:template match="{pattern}" priority="2"><wrong/></xsl:template>
            </xsl:transform>"#
        );
        let err = evaluate(&mut Xot::new(), "<doc/>", &xslt).unwrap_err();
        assert!(matches!(err.error, Error::Unsupported(_)), "{pattern}");
        assert!(err.span.is_some(), "{pattern}");
    }
}
