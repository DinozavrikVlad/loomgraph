(jsx_opening_element name: (identifier) @name) @reference.call
(jsx_self_closing_element name: (identifier) @name) @reference.call

; A CSS class named in markup: `className="card wide"`. The program splits
; the string into classes.
(jsx_attribute
  (property_identifier) @owner
  (string (string_fragment) @name)
  (#any-of? @owner "class" "className")) @reference.read
