    use super::*;
    const SAMPLE: &str = "## Settings file was created by plugin X v1.0.0\n\n[General]\n\n## Description\n# Setting type: Boolean\n# Default value: true\nEnabled = true\n\n## Pick one\n# Setting type: Mode\n# Default value: A\n# Acceptable values: C, A, B\nMode = A\n";
    #[test]
    fn parse_and_save() {
        let mut s = parse(SAMPLE);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].entries[0].display, DisplayType::Boolean);
        assert_eq!(s[0].entries[1].options(), vec!["A", "B", "C"]);
        s[0].entries[0].value = "false".into();
        let out = serialize(&s);
        assert!(out.starts_with("[General]\n\n## Description\n"));
        assert!(out.contains("Enabled = false\n\n"));
        let p = patch_text(SAMPLE, &s);
        assert!(p.starts_with("## Settings file"));
        assert!(p.contains("Enabled = false\n"));
    }

    #[test]
    fn entry_kinds_and_values() {
        let text = "[A]\n# Setting type: Boolean\nB = maybe\n## Several\n# Multiple values can be set at the same time by separating them with , (e.g. Debug, Warning)\n# Acceptable values: X, Y\n# Default value: X, Y\nM = Y, X,\nPlain = text\n#\nAfterEmptyComment = 1\n= no name\n[]\nOrphan = 1\n";
        let s = parse(text);
        let a = &s[0];
        assert_eq!(a.entries[0].display, DisplayType::Boolean);
        assert_eq!(a.entries[0].options(), vec!["true", "false", "maybe"]);
        let m = &a.entries[1];
        assert_eq!(m.display, DisplayType::MultiSelect);
        assert_eq!(m.options(), vec!["X", "Y"]);
        assert_eq!(m.multi_values(), vec!["Y", "X"]);
        assert_eq!(m.default_value().as_deref(), Some("X, Y"));
        assert!(m.comments[0].is_description && !m.comments[1].is_description);
        assert_eq!(a.entries[2].display, DisplayType::Input);
        assert!(a.entries[2].options().is_empty());
        assert_eq!(a.entries[2].default_value(), None);
        assert!(a.entries[3].comments.is_empty(), "a bare # is no comment");
        assert_eq!(a.entries.len(), 4);
        assert_eq!(s.len(), 1, "the section without a name is dropped");
    }

    #[test]
    fn patching_keeps_line_endings() {
        let text = "[S]\r\n  K = 1\r\nOther = x\r\n# K = comment\r\n[T]\r\nK = 2";
        let mut s = parse(text);
        s[0].entries[0].value = "5".into();
        let out = patch_text(text, &s);
        assert_eq!(out, "[S]\r\n  K = 5\r\nOther = x\r\n# K = comment\r\n[T]\r\nK = 2");
        let out = patch_text("[S]\nK = 1\n", &s);
        assert_eq!(out, "[S]\nK = 5\n");
        // set_value: a new key in an existing section, a new section
        let t = set_value("[S]\nK = 1\n", "S", "New", "v");
        assert!(t.contains("New = v"), "{t}");
        let t = set_value("[S]\nK = 1\n", "Z", "New", "v");
        assert!(t.ends_with("[Z]\nNew = v\n"), "{t}");
        let t = set_value("[S]\nK = 1\n", "S", "K", "2");
        assert_eq!(t, "[S]\nK = 2\n");
        let unnamed = vec![Section { name: " ".into(), entries: vec![] }];
        assert_eq!(serialize(&unnamed), "");
    }
