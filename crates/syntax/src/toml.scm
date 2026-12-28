; Highlighting of TOML. The names of captures are the kinds of `Highlight`.
; If two patterns capture the same node, the earlier one wins. If captures nest, the inner one wins.

(comment) @comment

; Also the keys in a table header, as `package` in `[package]`.
[(bare_key) (quoted_key)] @field
(string) @string
(escape_sequence) @escape
[(integer) (float) (offset_date_time) (local_date_time) (local_date) (local_time)] @number
(boolean) @boolean

["[" "]" "[[" "]]" "{" "}" "," "." "="] @punctuation
