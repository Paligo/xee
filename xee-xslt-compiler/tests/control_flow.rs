use xee_interpreter::error::Error;
use xee_xslt_compiler::evaluate;
use xot::Xot;

fn stylesheet(body: &str) -> String {
    format!(
        r#"<xsl:transform xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="3.0">
            <xsl:template match="/"><out>{body}</out></xsl:template>
        </xsl:transform>"#
    )
}

#[test]
fn try_and_catch_see_the_loop_focus() {
    let body = stylesheet(
        r#"<xsl:for-each select="doc/a">
            <xsl:try>
                <xsl:value-of select="concat(position(), '/', last(), '=', .)"/>
                <xsl:catch><fail/></xsl:catch>
            </xsl:try>
            <xsl:try select="error()">
                <xsl:catch><xsl:value-of select="concat('(', position(), '/', last(), '=', ., ')')"/></xsl:catch>
            </xsl:try>
        </xsl:for-each>"#,
    );
    let mut xot = Xot::new();
    let result = evaluate(&mut xot, "<doc><a>one</a><a>two</a></doc>", &body).unwrap();
    let root = result.one().unwrap().to_node().unwrap();
    assert_eq!(
        xot.to_string(root).unwrap(),
        "<out>1/2=one(1/2=one)2/2=two(2/2=two)</out>"
    );
}

#[test]
fn reject_select_with_sequence_constructor() {
    for (body, code) in [
        (
            r#"<xsl:try select="1"><extra/><xsl:catch/></xsl:try>"#,
            "XTSE3140",
        ),
        (
            r#"<xsl:try select="error()"><xsl:catch select="1"><extra/></xsl:catch></xsl:try>"#,
            "XTSE3150",
        ),
    ] {
        let err = evaluate(&mut Xot::new(), "<doc/>", &stylesheet(body)).unwrap_err();
        assert_eq!(err.error.code(), code);
    }
}

#[test]
fn next_iteration_requires_lexically_enclosing_iterate() {
    // A called template cannot set the caller's loop variables (W3C iterate-006, Michael Kay).
    let xslt = r#"<xsl:transform xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="3.0">
        <xsl:template match="/">
            <xsl:iterate select="doc/a">
                <xsl:param name="n" select="0"/>
                <xsl:call-template name="continue"/>
            </xsl:iterate>
        </xsl:template>
        <xsl:template name="continue">
            <xsl:next-iteration><xsl:with-param name="n" select="1"/></xsl:next-iteration>
        </xsl:template>
    </xsl:transform>"#;
    let err = evaluate(&mut Xot::new(), "<doc><a/></doc>", xslt).unwrap_err();
    assert!(matches!(err.error, Error::XTSE0010));
}
