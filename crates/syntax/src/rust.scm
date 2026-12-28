; Highlighting of Rust. The names of captures are the kinds of `Highlight`.
; If two patterns capture the same node, the earlier one wins. If captures nest, the inner one wins.

; Comments

(line_comment (outer_doc_comment_marker)) @doc_comment
(line_comment (inner_doc_comment_marker)) @doc_comment
(block_comment (outer_doc_comment_marker)) @doc_comment
(block_comment (inner_doc_comment_marker)) @doc_comment
(line_comment) @comment
(block_comment) @comment
(shebang) @comment

; Literals

(string_literal) @string
(raw_string_literal) @string
(char_literal) @string
(escape_sequence) @escape
(field_expression field: (integer_literal) @field)
(integer_literal) @number
(float_literal) @number
(boolean_literal) @boolean

; Pieces that keep one kind inside

(attribute_item) @attribute
(inner_attribute_item) @attribute
(lifetime) @lifetime
(label) @lifetime

; Names that the case tells

((identifier) @type (#eq? @type "Self"))
((type_identifier) @type (#eq? @type "Self"))
((identifier) @constant (#match? @constant "^[A-Z][A-Z0-9_]+$"))

; Declarations

(function_item name: (identifier) @function_declaration)
(function_signature_item name: (identifier) @function_declaration)
(macro_definition name: (identifier) @macro)
(type_parameter name: (type_identifier) @type_parameter)
(const_parameter name: (identifier) @constant)
(const_item name: (identifier) @constant)
(static_item name: (identifier) @constant)
(enum_variant name: (identifier) @variant)
(mod_item name: (identifier) @module)
(parameter pattern: (identifier) @parameter)
(parameter pattern: (mut_pattern (identifier) @parameter))
(closure_parameters (identifier) @parameter)
(closure_parameters (mut_pattern (identifier) @parameter))
(closure_parameters (parameter pattern: (identifier) @parameter))
(metavariable) @parameter

; Calls

(macro_invocation macro: (identifier) @macro "!" @macro)
(macro_invocation macro: (scoped_identifier name: (identifier) @macro) "!" @macro)
((call_expression function: (identifier) @variant) (#match? @variant "^[A-Z]"))
((call_expression function: (scoped_identifier name: (identifier) @variant)) (#match? @variant "^[A-Z]"))
(call_expression function: (identifier) @function_call)
(call_expression function: (scoped_identifier name: (identifier) @function_call))
(call_expression function: (field_expression field: (field_identifier) @function_call))
(generic_function function: (identifier) @function_call)
(generic_function function: (scoped_identifier name: (identifier) @function_call))
(generic_function function: (field_expression field: (field_identifier) @function_call))

; Types. A name with a capital letter in a path or in `use` is a type.

(primitive_type) @type
(type_identifier) @type
((scoped_identifier path: (identifier) @type) (#match? @type "^[A-Z]"))
((scoped_identifier path: (scoped_identifier name: (identifier) @type)) (#match? @type "^[A-Z]"))
((scoped_type_identifier path: (identifier) @type) (#match? @type "^[A-Z]"))
((use_declaration argument: (identifier) @type) (#match? @type "^[A-Z]"))
((use_declaration argument: (scoped_identifier name: (identifier) @type)) (#match? @type "^[A-Z]"))
((use_list (identifier) @type) (#match? @type "^[A-Z]"))
((use_list (scoped_identifier name: (identifier) @type)) (#match? @type "^[A-Z]"))
((scoped_use_list path: (identifier) @type) (#match? @type "^[A-Z]"))
((scoped_use_list path: (scoped_identifier name: (identifier) @type)) (#match? @type "^[A-Z]"))
((use_as_clause path: (scoped_identifier name: (identifier) @type)) (#match? @type "^[A-Z]"))
((use_as_clause alias: (identifier) @type) (#match? @type "^[A-Z]"))

; A macro call has only tokens. A name before `::` is a type if it starts with a capital letter, else a module.

((token_tree (identifier) @type . "::") (#match? @type "^[A-Z]"))
(token_tree (identifier) @module . "::")

; Other names with a capital letter are mostly enum variants: `None`, `Ordering::Less`.

((identifier) @variant (#match? @variant "^[A-Z]"))

; Modules: the other names in paths and in `use`

(scoped_identifier path: (identifier) @module)
(scoped_identifier path: (scoped_identifier name: (identifier) @module))
(scoped_type_identifier path: (identifier) @module)
(scoped_type_identifier path: (scoped_identifier name: (identifier) @module))
(scoped_use_list path: (identifier) @module)
(scoped_use_list path: (scoped_identifier name: (identifier) @module))
(use_declaration argument: (identifier) @module)
(use_declaration argument: (scoped_identifier name: (identifier) @module))
(use_list (identifier) @module)

; Fields

(field_identifier) @field
(shorthand_field_identifier) @field

; Keywords

(self) @receiver
(crate) @keyword
(super) @keyword
(mutable_specifier) @keyword
[
  "as" "async" "await" "break" "const" "continue" "default" "dyn" "else" "enum" "extern" "fn" "for" "gen" "if"
  "impl" "in" "let" "loop" "macro_rules!" "match" "mod" "move" "pub" "raw" "ref" "return" "static" "struct"
  "trait" "try" "type" "union" "unsafe" "use" "where" "while" "yield"
] @keyword

; Punctuation

["(" ")" "[" "]" "{" "}" "," ";" "." "::" ":" "->" "=>" "&"] @punctuation

; Operators. `<`, `>` and `|` also enclose generics and closure parameters, so they are operators only in a binary
; expression.

[
  "=" "==" "!=" "<=" ">=" "&&" "||" "!" "+" "-" "*" "/" "%" "^" "<<" ">>" "+=" "-=" "*=" "/=" "%=" "^=" "&=" "|="
  "<<=" ">>=" ".." "..=" "?"
] @operator
(binary_expression operator: ["<" ">" "|"] @operator)

; All other names

(identifier) @variable
