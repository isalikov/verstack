; Highlighting of SCSS: the part that CSS does not have. css.scm comes after it.
; The names of captures are the kinds of `Highlight`.

((property_name) @variable (#match? @variable "^\\$"))
[(variable) (namespace_name)] @variable
(interpolation ["#{" "}"] @variable)
; A custom property with `#{…}` in an argument, as `var(--#{$prefix}color)`, is a run of names and interpolations.
(arguments (identifier) @variable . (interpolation))
(arguments (interpolation) . (identifier) @variable)
(argument (identifier) @variable . (interpolation))
(argument (interpolation) . (identifier) @variable)
(placeholder) @attribute
(mixin_statement name: (identifier) @function_declaration)
(function_statement name: (identifier) @function_declaration)
(include_statement (identifier) @function_call)
(flag) @keyword

[
  "@at-root" "@container" "@debug" "@each" "@else" "@elseif" "@error" "@extend" "@for" "@forward" "@function" "@if"
  "@include" "@mixin" "@return" "@use" "@warn" "@while" "as" "from" "hide" "if" "in" "show" "through" "using" "with"
] @keyword
(binary_expression ["==" "!=" "<" "<=" ">" ">=" "%"] @operator)
