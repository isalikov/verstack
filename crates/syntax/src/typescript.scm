; Highlighting of TypeScript and TSX: the part that fits only their grammars. ecma.scm comes after it.
; The names of captures are the kinds of `Highlight`.

; Types. A built-in type is a word of the grammar.

(predefined_type _ @type)
(predefined_type) @type
(type_parameter name: (type_identifier) @type_parameter)
(type_identifier) @type
(this_type) @receiver
(nested_type_identifier module: (identifier) @type)
(enum_declaration name: (identifier) @type)
(internal_module name: (identifier) @type)
(extends_clause value: (identifier) @type)
(extends_clause value: (member_expression property: (property_identifier) @type))

; Declarations without a body

(function_signature name: (identifier) @function_declaration)
(method_signature name: [(property_identifier) (private_property_identifier)] @function_declaration)
(abstract_method_signature name: [(property_identifier) (private_property_identifier)] @function_declaration)

; Enum members

(enum_body name: (property_identifier) @variant)
(enum_assignment name: (property_identifier) @variant)

; Parameters

(required_parameter pattern: (identifier) @parameter)
(optional_parameter pattern: (identifier) @parameter)
(required_parameter pattern: (rest_pattern (identifier) @parameter))

; Keywords. `?` makes a member or a parameter optional.

[
  (property_signature "?" @keyword)
  (method_signature "?" @keyword)
  (public_field_definition "?" @keyword)
  (method_definition "?" @keyword)
  (optional_parameter "?" @keyword)
]
(conditional_type ["?" ":"] @operator)
(accessibility_modifier) @keyword
(override_modifier) @keyword
[
  "abstract" "accessor" "asserts" "declare" "enum" "global" "implements" "infer" "interface" "is" "keyof"
  "module" "namespace" "override" "private" "protected" "public" "readonly" "satisfies" "type" "unique symbol"
] @keyword

; Brackets of type arguments and type parameters, which are not comparisons

(type_arguments ["<" ">"] @punctuation)
(type_parameters ["<" ">"] @punctuation)
