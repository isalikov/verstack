; Highlighting of XML and SVG: docs/specs/languages-3.md, section 3. The names of captures are the kinds of
; `Highlight`. If two patterns capture the same node, the earlier one wins. If captures nest, the inner one wins.

(Comment) @comment
[(EntityRef) (CharRef) (PEReference)] @escape
[(AttValue) (EntityValue) (PubidLiteral) (SystemLiteral) (CDSect)] @string

; `<?xml version="1.0"?>` and other processing instructions

(XMLDecl "xml" @variable)
(XMLDecl ["version" "encoding" "standalone"] @attribute)
(XMLDecl [(VersionNum) (EncName) "yes" "no" "\"" "'"] @string)
(PI (PITarget) @variable)
(StyleSheetPI "xml-stylesheet" @variable)
(XmlModelPI "xml-model" @variable)

; The DOCTYPE and its declarations

(doctypedecl "DOCTYPE" @keyword)
(doctypedecl (Name) @type)
["ELEMENT" "ATTLIST" "ENTITY" "NOTATION"] @keyword

; Tags. A name with a prefix, as `svg:rect` or `xlink:href`, is one node.

[(STag (Name) @variable) (ETag (Name) @variable) (EmptyElemTag (Name) @variable)]
(Attribute (Name) @attribute)

["<" ">" "</" "/>" "<?" "?>" "<!" "="] @punctuation
