; Highlighting of the blocks of Markdown. The names of captures are the kinds of `Highlight`.
; The text of paragraphs, headings and table cells has its own grammar and query: markdown_inline.scm. Its kinds win.
; Code blocks, HTML, tables and front matter keep the colour of the editor text.

(atx_heading) @heading
(setext_heading) @heading
(block_quote) @quote
[(list_marker_minus) (list_marker_plus) (list_marker_star) (list_marker_dot) (list_marker_parenthesis)] @marker
(link_reference_definition (link_label) @constant)
(link_reference_definition (link_destination) @link_url)
(backslash_escape) @escape
