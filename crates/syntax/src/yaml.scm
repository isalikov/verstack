; Highlighting of YAML. The names of captures are the kinds of `Highlight`.
; If two patterns capture the same node, the earlier one wins. If captures nest, the inner one wins.

(comment) @comment

; A key is a key also if it looks like a number: `1: a`, `true: b`.
(block_mapping_pair key: (flow_node (plain_scalar (_) @field)))
(block_mapping_pair key: (flow_node [(double_quote_scalar) (single_quote_scalar)] @field))
(flow_pair key: (flow_node (plain_scalar (_) @field)))
(flow_pair key: (flow_node [(double_quote_scalar) (single_quote_scalar)] @field))

(boolean_scalar) @boolean
(null_scalar) @constant
[(integer_scalar) (float_scalar)] @number
; The other plain values are strings, also a date: One Dark Pro gives only TOML dates the colour of numbers.
(plain_scalar) @string
[(double_quote_scalar) (single_quote_scalar) (block_scalar)] @string
(escape_sequence) @escape

["&" "*" "|" ">"] @keyword
(tag) @keyword
[(anchor_name) (alias_name)] @variable

["[" "]" "{" "}" "," ":" "-" "---" "..." "?"] @punctuation
