//! What the user chooses. Reading and writing the file is the application's job.

use crate::analysis::Severity;
use crate::{Thread, hotspot};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub patterns: Vec<Pattern>,
    /// Overrides only, as `#rrggbb`.
    pub colors: BTreeMap<Severity, String>,
    /// Where the dialog to open dumps starts.
    pub directory: Option<String>,
    pub theme: Theme,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// What the operating system uses.
    #[default]
    System,
    Light,
    Dark,
}

/// A stack the user wants to recognise.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pattern {
    pub name: String,
    pub description: String,
    /// One piece of a Java frame per line, top frame first. Plain text.
    pub frames: String,
}

impl Settings {
    pub fn checked(self) -> Result<Settings, String> {
        for p in &self.patterns {
            if p.name.trim().is_empty() {
                return Err("Every pattern needs a name.".into());
            }
            if p.lines().is_empty() {
                return Err(format!("The pattern \"{}\" needs at least one frame.", p.name));
            }
        }
        let hex = |c: &str| c.strip_prefix('#').is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()));
        if let Some(color) = self.colors.values().find(|c| !hex(c)) {
            return Err(format!("\"{color}\" is not a color such as #c81e26."));
        }
        Ok(self)
    }
}

impl Pattern {
    /// The frame lines in the form the parsers give to frames.
    pub(crate) fn lines(&self) -> Vec<String> {
        self.frames
            .lines()
            .map(|l| {
                let l = l.trim();
                normal(l.strip_prefix("at ").unwrap_or(l).trim())
            })
            // `at` alone is what is left of `at ` once the line is trimmed.
            .filter(|l| !l.is_empty() && l != "at")
            .collect()
    }

    pub fn matches(&self, t: &Thread) -> bool {
        matches(&self.lines(), t)
    }
}

/// Applied to pattern lines and to frames alike: no module in the source part, and no `/`.
fn normal(frame: &str) -> String {
    hotspot::frame_text(frame).replace('/', ".")
}

/// Every line is part of a Java frame, in order from the top; other frames may come between.
pub(crate) fn matches(lines: &[String], t: &Thread) -> bool {
    let mut frames = t.frames().map(normal);
    !lines.is_empty() && lines.iter().all(|l| frames.any(|f| f.contains(l.as_str())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(frames: &str) -> Pattern {
        Pattern { name: "p".into(), frames: frames.into(), ..Default::default() }
    }

    #[test]
    fn matches_frames_in_order_with_gaps() {
        let text = "\"w\" #1 prio=5 tid=0x01 nid=0x1 runnable\n   java.lang.Thread.State: RUNNABLE\n\tat a.B$$Lambda/0x08.run(B.java)\n\t- locked <0x0a> (a a.Lock)\n\tat a.B.middle(java.base@21/B.java:2)\n\tat a.C.main(C.java:3)\n";
        let t = crate::parse("x", text).remove(0).threads.remove(0);
        assert!(pattern("  at a/B$$Lambda/0x08.run \n\nat a.C.main(java.base@21/C.java:3)").matches(&t));
        assert!(pattern("middle\nmain").matches(&t));
        assert!(!pattern("main\nmiddle").matches(&t), "order");
        assert!(!pattern("a.B\na.B\na.B").matches(&t), "one frame per line");
        assert!(!pattern("Middle").matches(&t), "case");
        assert!(!pattern("a.Lock").matches(&t), "Java frames only");
        assert!(!pattern(" \n").matches(&t));
    }

    #[test]
    fn a_line_pasted_from_a_javacore_matches_itself() {
        let text = "0SECTION       TITLE subcomponent dump routine\n3XMTHREADINFO      \"w\" J9VMThread:0x1, state:CW, prio=5\n4XESTACKTRACE                at java/lang/Object.wait(java.base@11/Object.java:221)\n";
        let t = crate::parse("x", text).remove(0).threads.remove(0);
        assert!(pattern("at java/lang/Object.wait(java.base@11/Object.java:221)").matches(&t));
    }

    #[test]
    fn settings_from_before_the_theme_still_load() {
        let old: Settings = serde_json::from_str(r#"{"directory":"d"}"#).unwrap();
        assert_eq!((old.theme, old.directory.as_deref()), (Theme::System, Some("d")));
        assert_eq!(serde_json::to_value(Settings { theme: Theme::Dark, ..old }).unwrap()["theme"], "dark");
    }

    #[test]
    fn rejects_blank_patterns_and_bad_colors() {
        let with = |p| Settings { patterns: vec![p], ..Default::default() }.checked();
        assert!(with(pattern("a.B")).is_ok());
        assert!(with(pattern("  at \n \t\nat\n")).is_err());
        assert!(with(Pattern { name: " ".into(), frames: "a".into(), ..Default::default() }).is_err());
        let color = |c: &str| Settings { colors: [(Severity::Blocked, c.to_string())].into(), ..Default::default() }.checked();
        assert!(color("#C81e26").is_ok());
        for bad in ["c81e26", "#c81e2", "#c81e266", "#+81e26", "#c81e2g", "red", "#ééé"] {
            assert!(color(bad).is_err(), "{bad}");
        }
    }
}
