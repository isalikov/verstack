//! Every editor function that a person can call. The IDs (`editor::Left` and so on) are stable: keymaps refer to
//! them. `app` binds the keys in the key context [`KEY_CONTEXT`](crate::KEY_CONTEXT).

gpui_kit::actions!(
    editor,
    [
        Left,
        Right,
        Up,
        Down,
        PreviousWord,
        NextWord,
        LineStart,
        LineEnd,
        TextStart,
        TextEnd,
        PageUp,
        PageDown,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectPreviousWord,
        SelectNextWord,
        SelectLineStart,
        SelectLineEnd,
        SelectTextStart,
        SelectTextEnd,
        SelectPageUp,
        SelectPageDown,
        SelectAll,
        ExtendSelection,
        ShrinkSelection,
        /// Removes all carets except the primary one. With one caret, removes the selection.
        Escape,
        /// Breaks the line at each caret.
        Enter,
        /// Indents the selected lines, or puts spaces to the next indent stop.
        Tab,
        /// Unindent Line or Selection.
        Unindent,
        Backspace,
        Delete,
        DeleteToWordStart,
        DeleteToWordEnd,
        Copy,
        Cut,
        Paste,
        Undo,
        Redo,
        /// Comments the touched lines, or uncomments them.
        CommentWithLineComment,
        DuplicateLineOrSelection,
        DeleteLine,
        MoveLineUp,
        MoveLineDown,
        /// A new line below the caret line, which does not change.
        StartNewLine,
        JoinLines,
        /// ⌃G: the word at the caret, then the next occurrence of the selection.
        AddSelectionForNextOccurrence,
        /// ⌃⇧G: removes the selection that ⌃G added last.
        UnselectOccurrence,
        /// ⌘⌃G.
        SelectAllOccurrences,
        /// F2: the next problem of the highest kind in the file.
        NextHighlightedError,
        /// ⇧F2.
        PreviousHighlightedError,
        /// ⌘F1: the problem popup at the caret. The owner of the view shows it; a second ⌘F1 shows the full text.
        ErrorDescription,
        /// F1, ⌃J: Quick Documentation at the caret. The owner of the view shows it.
        QuickDocumentation,
        /// Opens the panel of emoji and symbols of the system.
        ShowCharacterPalette,
    ]
);
