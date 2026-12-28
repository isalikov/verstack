; Highlighting of protobuf. The names of captures are the kinds of `Highlight`.
; If two patterns capture the same node, the earlier one wins. If captures nest, the inner one wins.

(comment) @comment
(string) @string
((reserved_identifier) @string (#match? @string "^[\"']"))
(reserved_identifier) @field
(escape_sequence) @escape
[(int_lit) (float_lit)] @number
[(true) (false)] @boolean
(constant (full_ident) @constant)

; Names. An option name has no colour.

(package (full_ident) @module)
[(message_name) (enum_name) (service_name) (message_or_enum_type)] @type
(extend (full_ident) @type)
(rpc_name) @function_declaration
(field (identifier) @field)
(map_field (identifier) @field)
(oneof_field (identifier) @field)
(oneof (identifier) @field)
(enum_field (identifier) @variant)

; Keywords, also the scalar types

[
  "bool" "bytes" "double" "edition" "enum" "export" "extend" "extensions" "fixed32" "fixed64" "float" "group"
  "import" "int32" "int64" "local" "map" "max" "message" "oneof" "option" "optional" "package" "public" "repeated"
  "required" "reserved" "returns" "rpc" "service" "sfixed32" "sfixed64" "sint32" "sint64" "stream" "string"
  "syntax" "to" "uint32" "uint64" "weak"
] @keyword

["=" "+" "-"] @operator
["(" ")" "[" "]" "{" "}" "<" ">" "," ";" "." ":" "/"] @punctuation
