; Highlighting of JSX in JavaScript and TSX. ecma.scm comes after it.
; The names of captures are the kinds of `Highlight`.

; A tag with a capital letter is a component, and its colour is that of a type.

([
  (jsx_opening_element name: (identifier) @type)
  (jsx_closing_element name: (identifier) @type)
  (jsx_self_closing_element name: (identifier) @type)
] (#match? @type "^[A-Z]"))
[
  (jsx_opening_element name: (member_expression object: (identifier) @type property: (property_identifier) @type))
  (jsx_closing_element name: (member_expression object: (identifier) @type property: (property_identifier) @type))
  (jsx_self_closing_element
    name: (member_expression object: (identifier) @type property: (property_identifier) @type))
]
(html_character_reference) @variable
(jsx_attribute (property_identifier) @attribute)
(jsx_attribute (jsx_namespace_name) @attribute)

(jsx_expression ["{" "}"] @keyword)
(jsx_opening_element ["<" ">"] @punctuation)
(jsx_closing_element ["</" ">"] @punctuation)
(jsx_self_closing_element ["<" "/>"] @punctuation)
