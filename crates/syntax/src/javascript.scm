; Highlighting of JavaScript: the part that fits only its grammar. ecma.scm comes after it, and jsx.scm before it.
; The names of captures are the kinds of `Highlight`.

(class_declaration name: (identifier) @type)
(class name: (identifier) @type)
(class_heritage (identifier) @type)
(class_heritage (member_expression property: (property_identifier) @type))

(formal_parameters (identifier) @parameter)
(formal_parameters (assignment_pattern left: (identifier) @parameter))
(formal_parameters (rest_pattern (identifier) @parameter))
