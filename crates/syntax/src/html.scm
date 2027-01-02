; Highlighting of HTML: docs/specs/languages-3.md, section 3. The names of captures are the kinds of `Highlight`.
; If two patterns capture the same node, the earlier one wins. If captures nest, the inner one wins.

(comment) @comment
(entity) @escape
[(attribute_value) (quoted_attribute_value)] @string
(attribute_name) @attribute
[(tag_name) (erroneous_end_tag_name)] @variable

; `<!DOCTYPE html>`: the text after `DOCTYPE` is no node of its own.
(doctype "doctype" @variable)
(doctype) @attribute

["<" ">" "</" "/>" "<!" "="] @punctuation
