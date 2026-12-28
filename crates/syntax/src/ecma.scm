; Highlighting of JavaScript, TypeScript and TSX: the part that fits all three grammars. It comes after the parts of
; each grammar, javascript.scm, typescript.scm and jsx.scm, because its patterns are the most general.
; The names of captures are the kinds of `Highlight`.
; If two patterns capture the same node, the earlier one wins. If captures nest, the inner one wins.

; Comments

[(comment) (html_comment) (hash_bang_line)] @comment

; Literals. In a template only the text has the colour of a string, so the code in `${…}` has its own colours.

(string) @string
(template_string "`" @string)
(template_string (string_fragment) @string)
(escape_sequence) @escape
(template_substitution ["${" "}"] @keyword)
(regex) @variable
(regex "/" @variable)
(regex_flags) @keyword
(number) @number
[(true) (false) (null) (undefined)] @boolean

; Receivers: also the object before a `.`, as `console` in `console.log`.

[(this) (super)] @receiver
((identifier) @constant (#match? @constant "^[A-Z][A-Z0-9_]+$"))
(member_expression object: (identifier) @receiver)

; Functions and methods, where they are declared and where they are called

(function_declaration name: (identifier) @function_declaration)
(function_expression name: (identifier) @function_declaration)
(generator_function_declaration name: (identifier) @function_declaration)
(generator_function name: (identifier) @function_declaration)
(method_definition name: [(property_identifier) (private_property_identifier)] @function_declaration)
(variable_declarator
  name: (identifier) @function_declaration
  value: [(arrow_function) (function_expression) (generator_function)])
(pair
  key: (property_identifier) @function_declaration
  value: [(arrow_function) (function_expression) (generator_function)])
(call_expression function: (identifier) @function_call)
(call_expression
  function: (member_expression property: [(property_identifier) (private_property_identifier)] @function_call))
(new_expression constructor: (identifier) @function_call)
(decorator "@" @function_call)
(decorator (identifier) @function_call)
(decorator (member_expression property: (property_identifier) @function_call))
(decorator (call_expression function: (identifier) @function_call))
(decorator (call_expression function: (member_expression property: (property_identifier) @function_call)))

; Parameters. The other forms differ between the grammars.

(arrow_function parameter: (identifier) @parameter)

; Properties and other names

[(property_identifier) (private_property_identifier) (shorthand_property_identifier)] @field
(identifier) @variable
(shorthand_property_identifier_pattern) @variable

; Keywords

(meta_property) @keyword
(generator_function_declaration "*" @keyword)
(generator_function "*" @keyword)
(method_definition "*" @keyword)
(yield_expression "*" @keyword)
[
  "as" "async" "await" "break" "case" "catch" "class" "const" "continue" "debugger" "default" "delete" "do" "else"
  "export" "extends" "finally" "for" "from" "function" "get" "if" "import" "in" "instanceof" "let" "new" "of"
  "return" "set" "static" "switch" "throw" "try" "typeof" "using" "var" "void" "while" "with" "yield" "=>"
] @keyword

; Operators and punctuation

(ternary_expression ["?" ":"] @operator)
[
  "=" "+=" "-=" "*=" "/=" "%=" "**=" "<<=" ">>=" ">>>=" "&=" "^=" "|=" "&&=" "||=" "??=" "+" "-" "*" "/" "%" "**"
  "++" "--" "==" "===" "!=" "!==" "<" "<=" ">" ">=" "<<" ">>" ">>>" "&" "|" "^" "~" "!" "&&" "||" "??"
] @operator
["(" ")" "[" "]" "{" "}" "," ";" "." ":" "..." (optional_chain)] @punctuation
