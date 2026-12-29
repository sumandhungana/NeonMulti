//! Reads as much of XML as `pom.xml` files need: elements and their text.

/// The deepest nesting that is accepted.
const MAXIMUM_DEPTH: usize = 100;

/// An element, without its attributes.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Element {
    /// The name without the prefix of a namespace.
    pub(crate) name: String,
    /// All text directly in it.
    text: String,
    pub(crate) children: Vec<Element>,
}

impl Element {
    /// The first element in this one with a name.
    pub(crate) fn child(&self, name: &str) -> Option<&Self> {
        self.children.iter().find(|child| child.name == name)
    }

    /// The elements in the first one with a name.
    pub(crate) fn children_of(&self, name: &str) -> impl Iterator<Item = &Self> {
        self.child(name)
            .into_iter()
            .flat_map(|child| &child.children)
    }

    pub(crate) fn text(&self) -> &str {
        self.text.trim()
    }

    /// The text of the first element with a name, unless there is none.
    pub(crate) fn text_of(&self, name: &str) -> Option<&str> {
        let text = self.child(name)?.text();
        (!text.is_empty()).then_some(text)
    }
}

/// Parses a document. The error contains the number of a line.
pub(crate) fn parse(document: &str) -> Result<Element, String> {
    let mut rest = document;
    parse_rest(&mut rest).map_err(|problem| {
        let position = document.len() - rest.len();
        let line = document[..position].matches('\n').count() + 1;
        format!("line {line}: {problem}")
    })
}

/// Parses a document and leaves what follows the last complete part in `rest`.
fn parse_rest(rest: &mut &str) -> Result<Element, &'static str> {
    // The elements around the current position. The first stands for the document.
    let mut open = vec![Element::default()];
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("<!--") {
            *rest = after_end(after, "-->").ok_or("a comment has no end")?.1;
        } else if let Some(after) = rest.strip_prefix("<![CDATA[") {
            let (text, after) = after_end(after, "]]>").ok_or("a CDATA section has no end")?;
            if let Some(element) = open.last_mut() {
                element.text.push_str(text);
            }
            *rest = after;
        } else if let Some(after) = rest.strip_prefix("<?") {
            *rest = after_end(after, "?>").ok_or("an instruction has no end")?.1;
        } else if rest.starts_with("<!") {
            return Err("document types are not supported");
        } else if let Some(after) = rest.strip_prefix("</") {
            let (name, after) = after_end(after, ">").ok_or("a tag has no end")?;
            let element = open
                .pop()
                .filter(|element| element.name == local(name.trim()));
            let (Some(element), Some(outer)) = (element, open.last_mut()) else {
                return Err("an end tag does not match its start");
            };
            outer.children.push(element);
            *rest = after;
        } else if let Some(after) = rest.strip_prefix('<') {
            let end = tag_end(after).ok_or("a tag has no end")?;
            let (tag, after) = (&after[..end], &after[end + 1..]);
            let is_empty = tag.ends_with('/');
            let name = tag.trim_end_matches('/').split_whitespace().next();
            let element = Element {
                name: local(name.ok_or("a tag has no name")?).to_owned(),
                ..Element::default()
            };
            if is_empty {
                if let Some(outer) = open.last_mut() {
                    outer.children.push(element);
                }
            } else if open.len() > MAXIMUM_DEPTH {
                return Err("too many elements within each other");
            } else {
                open.push(element);
            }
            *rest = after;
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            if let Some(element) = open.last_mut() {
                add_text(&mut element.text, &rest[..end]);
            }
            *rest = &rest[end..];
        }
    }
    let document = open.pop().filter(|_| open.is_empty());
    let mut elements = document
        .ok_or("an element has no end")?
        .children
        .into_iter();
    match (elements.next(), elements.next()) {
        (Some(element), None) => Ok(element),
        _ => Err("there must be one outermost element"),
    }
}

/// Splits text at the first occurrence of another one, which is in neither part.
fn after_end<'t>(text: &'t str, end: &str) -> Option<(&'t str, &'t str)> {
    text.split_once(end)
}

/// Finds the `>` that ends a tag. Values of attributes can contain others.
fn tag_end(text: &str) -> Option<usize> {
    let mut quote = None;
    text.char_indices().find_map(|(index, c)| {
        match quote {
            Some(open) if open == c => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => return Some(index),
            None => {}
        }
        None
    })
}

fn local(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, name)| name)
}

/// Adds text and replaces its entities. Unknown ones stay as they are: some old files use names
/// from HTML for the names of people.
fn add_text(target: &mut String, mut text: &str) {
    while let Some((before, after)) = text.split_once('&') {
        target.push_str(before);
        text = after;
        let entity = after.split_once(';').and_then(|(name, after)| {
            let number = name.strip_prefix('#');
            let character = match name {
                "lt" => '<',
                "gt" => '>',
                "amp" => '&',
                "quot" => '"',
                "apos" => '\'',
                _ => char::from_u32(match number?.strip_prefix('x') {
                    Some(digits) => u32::from_str_radix(digits, 16).ok()?,
                    None => number?.parse().ok()?,
                })?,
            };
            Some((character, after))
        });
        match entity {
            Some((character, after)) => {
                target.push(character);
                text = after;
            }
            None => target.push('&'),
        }
    }
    target.push_str(text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_and_text_are_read() {
        let source = "\u{feff}<?xml version='1.0'?>\n<!-- <x> -->
            <m:project xmlns:m=\"a>b\"><a> 1 &lt;&#65;&#x42;&oslash;& </a ><b/><c x='/'/>
            <d>x<!-- y -->z<![CDATA[<&amp;]]></d><a>2</a></m:project>\n";
        let project = parse(source.trim_start_matches('\u{feff}')).unwrap();
        assert_eq!(project.name, "project");
        let names: Vec<_> = project.children.iter().map(|child| &*child.name).collect();
        assert_eq!(names, ["a", "b", "c", "d", "a"]);
        assert_eq!(project.text_of("a"), Some("1 <AB&oslash;&"));
        assert_eq!(project.text_of("b"), None);
        assert_eq!(project.text_of("d"), Some("xz<&amp;"));
        assert_eq!(project.text_of("e"), None);
    }

    #[test]
    fn mistakes_are_reported() {
        for (source, message) in [
            ("", "line 1: there must be one outermost element"),
            ("<a/><b/>", "line 1: there must be one outermost element"),
            (
                "<a>\n<b></a>",
                "line 2: an end tag does not match its start",
            ),
            ("</a>", "line 1: an end tag does not match its start"),
            ("</>", "line 1: an end tag does not match its start"),
            ("<a>\n", "line 2: an element has no end"),
            ("<a", "line 1: a tag has no end"),
            ("< >", "line 1: a tag has no name"),
            ("<!-- a", "line 1: a comment has no end"),
            ("<!DOCTYPE a>", "line 1: document types are not supported"),
        ] {
            assert_eq!(parse(source), Err(message.to_owned()), "{source}");
        }
        let deep = parse(&"<a>".repeat(100_000));
        assert!(deep.unwrap_err().contains("too many elements"));
    }
}
