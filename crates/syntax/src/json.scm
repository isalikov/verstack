; Highlighting of JSON and JSON with Comments. The names of captures are the kinds of `Highlight`.
; If two patterns capture the same node, the earlier one wins. If captures nest, the inner one wins.

(comment) @comment

; A key has the colour of a field, so that it does not look like a string value.
(pair key: (string) @field)
(string) @string
(escape_sequence) @escape
(number) @number
; One Dark Pro gives these the colour of enum variants.
[(true) (false) (null)] @variant

["{" "}" "[" "]" "," ":"] @punctuation
