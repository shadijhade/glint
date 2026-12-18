//! The formulas of Office's documents, each written in a line, such as `x^2`.

use super::xml::Xml;

/// The formula, or the part of one, in the element that was opened last.
pub(super) fn formula(xml: &mut Xml<'_>) -> String {
    let mut written = String::new();
    while let Some(element) = xml.element() {
        let part = match element.name() {
            "t" => xml.text(),
            "f" => {
                let [over, under] = parts(xml, ["num", "den"]);
                format!("{}/{}", grouped(&over), grouped(&under))
            }
            "rad" => {
                let [degree, of] = parts(xml, ["deg", "e"]);
                format!("{degree}√{}", grouped(&of))
            }
            "sSup" | "sSub" | "sSubSup" => {
                let [of, below, above] = parts(xml, ["e", "sub", "sup"]);
                let signed = |sign: &str, part: &str| {
                    let part = (!part.is_empty()).then(|| grouped(part));
                    part.map_or_else(String::new, |part| format!("{sign}{part}"))
                };
                format!("{of}{}{}", signed("_", &below), signed("^", &above))
            }
            name if name.ends_with("Pr") => {
                xml.skip();
                continue;
            }
            _ => formula(xml),
        };
        written.push_str(&part);
    }
    written
}

/// The formulas in those of the elements ahead that have these names.
fn parts<const N: usize>(xml: &mut Xml<'_>, names: [&str; N]) -> [String; N] {
    let mut parts = [const { String::new() }; N];
    while let Some(element) = xml.element() {
        match names.iter().position(|name| *name == element.name()) {
            Some(at) => parts[at] = formula(xml),
            None => xml.skip(),
        }
    }
    parts
}

/// `part` as one thing, whatever is beside it.
fn grouped(part: &str) -> String {
    let part = part.trim();
    if part.chars().all(char::is_alphanumeric) {
        part.to_owned()
    } else {
        format!("({part})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formula_is_written_in_a_line() {
        let written = |xml: &str| formula(&mut Xml::new(xml));
        let run = |text: &str| format!("<m:r><m:rPr><m:sty/></m:rPr><m:t>{text}</m:t></m:r>");
        assert_eq!(
            written(&format!(
                "{}<m:f><m:fPr/><m:num>{}</m:num><m:den>{}</m:den></m:f>",
                run("y="),
                run("a+1"),
                run("2")
            )),
            "y=(a+1)/2"
        );
        assert_eq!(
            written(&format!(
                "<m:sSup><m:e>{}</m:e><m:sup>{}</m:sup></m:sSup><m:sSub><m:e>{}</m:e><m:sub>{}</m:sub></m:sSub>",
                run("x"),
                run("2"),
                run("a"),
                run("i+1")
            )),
            "x^2a_(i+1)"
        );
        assert_eq!(
            written(&format!(
                "<m:rad><m:deg>{}</m:deg><m:e>{}</m:e></m:rad>",
                run("3"),
                run("x")
            )),
            "3√x"
        );
        // What is of another kind is written as it comes.
        assert_eq!(written(&format!("<m:d><m:dPr/><m:e>{}</m:e></m:d>", run("b"))), "b");
    }
}
