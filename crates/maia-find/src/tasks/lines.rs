//! Manifests read line by line: Makefiles, justfiles and Taskfiles.

use super::List;

/// The targets of a Makefile, without the special ones, patterns and variables. What is told
/// about one is the comment above it, or the one behind it that begins with `##`.
pub(super) fn targets(text: &str) -> List {
    let mut tasks = List::default();
    let mut comment = "";
    for line in text.lines() {
        let above = std::mem::take(&mut comment);
        if let Some(text) = line.strip_prefix('#') {
            comment = text.trim_start_matches('#').trim();
            continue;
        }
        if line.starts_with(['\t', ' ']) {
            continue;
        }
        let Some((names, rest)) = line.split_once(':') else {
            continue;
        };
        // `a := b`, `a ::= b` and `a = b:c` are variables.
        let variable = rest.starts_with('=') || rest.starts_with(":=") || names.contains('=');
        if variable || names.trim_start().starts_with("export ") {
            continue;
        }
        let detail = rest.split_once("##").map_or(above, |(_, behind)| behind);
        for name in names.split_whitespace() {
            if !name.starts_with('.') && !name.contains(['%', '$', '(', ')']) {
                tasks.add(name, &["make"], detail);
            }
        }
    }
    tasks
}

/// The recipes of a justfile that are not private. What is told about one is the comment above
/// it, or else the parameters it takes.
pub(super) fn recipes(text: &str) -> List {
    const WORDS: [&str; 6] = ["set", "alias", "export", "import", "mod", "unexport"];
    let mut tasks = List::default();
    let (mut comment, mut private) = ("", false);
    for line in text.lines() {
        if line.trim().is_empty() {
            (comment, private) = ("", false);
            continue;
        }
        if line.starts_with([' ', '\t']) {
            continue;
        }
        if let Some(text) = line.strip_prefix('#') {
            if !text.starts_with('!') {
                comment = text.trim();
            }
            continue;
        }
        if line.starts_with('[') {
            private |= line.contains("private");
            continue;
        }
        let above = std::mem::take(&mut comment);
        let hidden = std::mem::take(&mut private);
        let line = line.strip_prefix('@').unwrap_or(line);
        let letter = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
        let (name, rest) = line.split_at(line.find(|c| !letter(c)).unwrap_or(line.len()));
        let word = WORDS.contains(&name) && rest.starts_with(' ');
        let odd = name.starts_with(|c: char| c == '_' || c.is_ascii_digit());
        let Some(parameters) = parameters(rest).filter(|_| !word && !odd && !hidden) else {
            continue;
        };
        let detail = if above.is_empty() { parameters } else { above };
        tasks.add(name, &["just"], detail);
    }
    tasks
}

/// What stands before the colon that ends the head of a recipe; `None` when there is none, as in
/// `name := value`. A colon in quotes belongs to a parameter.
fn parameters(rest: &str) -> Option<&str> {
    let mut quote = None;
    for (at, c) in rest.char_indices() {
        match (quote, c) {
            (Some(end), _) => quote = (c != end).then_some(end),
            (None, '"' | '\'') => quote = Some(c),
            (None, ':') => {
                let (before, after) = rest.split_at(at);
                return (!after.starts_with(":=")).then_some(before);
            }
            _ => {}
        }
    }
    None
}

/// The tasks of a Taskfile: the keys below `tasks:`, with what `desc` says.
pub(super) fn taskfile(text: &str) -> List {
    let mut found: Vec<(&str, &str)> = Vec::new();
    let (mut inside, mut indent) = (false, None);
    for line in text.lines() {
        let line = line.trim_end();
        let body = line.trim_start();
        if body.is_empty() || body.starts_with('#') {
            continue;
        }
        let lead = line.len() - body.len();
        if lead == 0 {
            inside = body == "tasks:";
            continue;
        }
        if !inside {
            continue;
        }
        let quotes = ['"', '\''];
        let names = *indent.get_or_insert(lead);
        if lead == names {
            let name = body.strip_suffix(':');
            let name = name.or_else(|| body.split_once(": ").map(|(name, _)| name));
            found.extend(name.map(|name| (name.trim_matches(quotes), "")));
        } else if lead > names
            && let Some(told) = body.strip_prefix("desc:")
            && let Some((_, detail)) = found.last_mut()
            && detail.is_empty()
        {
            *detail = told.trim().trim_matches(quotes);
        }
    }
    let mut tasks = List::default();
    for (name, detail) in found {
        tasks.add(name, &["task"], detail);
    }
    tasks
}
