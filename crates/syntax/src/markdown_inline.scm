; Highlighting of the text of Markdown paragraphs, headings and table cells. The names of captures are the kinds of
; `Highlight`. If captures nest, the inner one wins.

; The backticks win over the code.
(code_span_delimiter) @marker
(code_span) @code
(emphasis) @emphasis
(strong_emphasis) @strong
[(link_text) (image_description)] @link_text
[(link_destination) (uri_autolink) (email_autolink)] @link_url
(backslash_escape) @escape
