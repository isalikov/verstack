; Highlighting of CSS, and the part of SCSS that is the same. scss.scm comes before it in SCSS.
; The names of captures are the kinds of `Highlight`.
; If two patterns capture the same node, the earlier one wins. If captures nest, the inner one wins.

[(comment) (js_comment)] @comment
(string_value) @string
(escape_sequence) @escape

; Selectors. A class name keeps one colour inside, so a class name with SCSS `#{…}` gets it only on its text.

(class_selector "." @attribute)
(class_selector (class_name) @attribute (#not-match? @attribute "#\\{"))
(class_selector (class_name (identifier) @attribute))
(attribute_name) @attribute
(id_selector "#" @function_call)
(id_name) @function_call
(pseudo_class_selector ":" @variant)
(pseudo_class_selector (class_name) @variant)
(pseudo_element_selector "::" @variant)
(pseudo_element_selector (tag_name) @variant)
[(tag_name) (universal_selector) (nesting_selector)] @variable

; Values

((property_name) @variable (#match? @variable "^--"))
((plain_value) @variable (#match? @variable "^--"))
[(integer_value) (float_value)] @number
(unit) @variable
[(plain_value) (color_value) (keyword_query)] @constant
(function_name) @function_call
(keyframes_name) @variable

; Keywords and operators

[(at_keyword) (important) (from)] @keyword
["@charset" "@import" "@keyframes" "@media" "@namespace" "@scope" "@supports" "selector" "to"] @keyword
["and" "not" "only" "or"] @operator
(binary_expression ["+" "-" "*" "/"] @operator)

["(" ")" "[" "]" "{" "}" "," ";" ":" "::" "." ">" "+" "~"] @punctuation
