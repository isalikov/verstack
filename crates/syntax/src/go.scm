; Highlighting of Go. The names of captures are the kinds of `Highlight`.
; If two patterns capture the same node, the earlier one wins. If captures nest, the inner one wins.

(comment) @comment
[(interpreted_string_literal) (raw_string_literal) (rune_literal)] @string
(escape_sequence) @escape
[(int_literal) (float_literal) (imaginary_literal)] @number
[(true) (false)] @boolean
[(nil) (iota)] @constant

; Types. One Dark Pro gives the built-in types the colour of keywords.

((type_identifier) @keyword
  (#any-of? @keyword
    "any" "bool" "byte" "comparable" "complex64" "complex128" "error" "float32" "float64" "int" "int8" "int16"
    "int32" "int64" "rune" "string" "uint" "uint8" "uint16" "uint32" "uint64" "uintptr"))
(type_parameter_declaration name: (identifier) @type_parameter)
(type_identifier) @type
(package_clause (package_identifier) @module)

; Functions and methods, also the built-in ones

(function_declaration name: (identifier) @function_declaration)
(method_declaration name: (field_identifier) @function_declaration)
(method_elem name: (field_identifier) @function_declaration)
(call_expression function: (identifier) @function_call)
(call_expression function: (selector_expression field: (field_identifier) @function_call))

; Names

(const_spec name: (identifier) @constant)
(parameter_declaration name: (identifier) @parameter)
(variadic_parameter_declaration name: (identifier) @parameter)
(field_identifier) @field
[(identifier) (package_identifier) (blank_identifier)] @variable

; Keywords. `*` and `&` of pointers have the colour of keywords.

(pointer_type "*" @keyword)
(unary_expression operator: ["*" "&"] @keyword)
[
  "break" "case" "chan" "const" "continue" "default" "defer" "else" "fallthrough" "for" "func" "go" "goto" "if"
  "import" "interface" "map" "package" "range" "return" "select" "struct" "switch" "type" "var"
] @keyword

; Operators and punctuation

[
  "=" ":=" "+=" "-=" "*=" "/=" "%=" "&=" "|=" "^=" "<<=" ">>=" "&^=" "+" "-" "*" "/" "%" "&" "|" "^" "<<" ">>" "&^"
  "==" "!=" "<" "<=" ">" ">=" "&&" "||" "!" "<-" "++" "--" "~"
] @operator
["(" ")" "[" "]" "{" "}" "," ";" "." ":" "..."] @punctuation
