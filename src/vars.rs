use std::collections::HashMap;

#[derive(Clone, Debug)]
enum VarValue {
    Recursive(String),
    Simple(String),
}

#[derive(Clone, Debug, Default)]
pub struct AutoVars {
    pub target: String,
    pub first_prereq: String,
    pub all_prereqs: String,
    pub stem: String,
}

#[derive(Clone, Debug, Default)]
pub struct Vars {
    map: HashMap<String, VarValue>,
}

impl Vars {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_recursive(&mut self, name: &str, value: String) {
        self.map.insert(name.to_string(), VarValue::Recursive(value));
    }

    pub fn set_simple(&mut self, name: &str, value: String) {
        self.map.insert(name.to_string(), VarValue::Simple(value));
    }

    pub fn set_default(&mut self, name: &str, value: String) {
        if !self.map.contains_key(name) {
            self.set_recursive(name, value);
        }
    }

    pub fn append(&mut self, name: &str, value: String) {
        match self.map.get_mut(name) {
            Some(VarValue::Recursive(v)) | Some(VarValue::Simple(v)) => {
                if !v.is_empty() {
                    v.push(' ');
                }
                v.push_str(&value);
            }
            None => {
                self.map.insert(name.to_string(), VarValue::Recursive(value));
            }
        }
    }

    /// Expand `$(NAME)`, `$@`, `$<`, `$^`, `$*`, and `$$` -> `$`.
    /// Bare `$X` (like shell `$HOME`) is left untouched on purpose.
    pub fn expand(&self, text: &str, autos: &AutoVars) -> String {
        self.expand_at(text, autos, 0)
    }

    fn expand_at(&self, text: &str, autos: &AutoVars, depth: usize) -> String {
        let mut out = String::new();
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch != '$' {
                out.push(ch);
                continue;
            }
            match chars.peek().copied() {
                None => out.push('$'),
                Some('$') => {
                    chars.next();
                    out.push('$');
                }
                Some('(') | Some('{') => {
                    let open = chars.next().unwrap();
                    let close = if open == '(' { ')' } else { '}' };
                    let mut depth_p = 1usize;
                    let mut name = String::new();
                    while let Some(c) = chars.next() {
                        if c == open {
                            depth_p += 1;
                            name.push(c);
                        } else if c == close {
                            depth_p -= 1;
                            if depth_p == 0 {
                                break;
                            }
                            name.push(c);
                        } else {
                            name.push(c);
                        }
                    }
                    out.push_str(&self.lookup_at(&name, autos, depth));
                }
                Some('@') => {
                    chars.next();
                    out.push_str(&autos.target);
                }
                Some('<') => {
                    chars.next();
                    out.push_str(&autos.first_prereq);
                }
                Some('^') => {
                    chars.next();
                    out.push_str(&autos.all_prereqs);
                }
                Some('*') => {
                    chars.next();
                    out.push_str(&autos.stem);
                }
                Some(other) => {
                    // Leave it for the shell (e.g. $HOME).
                    out.push('$');
                    out.push(other);
                    chars.next();
                }
            }
        }
        out
    }

    fn lookup_at(&self, name: &str, autos: &AutoVars, depth: usize) -> String {
        match name {
            "@" => return autos.target.clone(),
            "<" => return autos.first_prereq.clone(),
            "^" => return autos.all_prereqs.clone(),
            "*" => return autos.stem.clone(),
            _ => {}
        }
        if depth > 32 {
            return String::new();
        }
        match self.map.get(name) {
            Some(VarValue::Simple(v)) => v.clone(),
            Some(VarValue::Recursive(v)) => self.expand_at(v, autos, depth + 1),
            None => String::new(),
        }
    }
}
