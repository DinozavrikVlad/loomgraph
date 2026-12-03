
; Objective-C, read on top of the C query. A class is its `@interface`, or
; its `@implementation` where the interface is out of sight; a category
; adds methods to the class it names. A method is named by the first part
; of its selector: `start` for `start:with:`.
(class_interface . (identifier) @name !category) @definition.type
(class_implementation . (identifier) @name !category) @definition.type
(class_interface . (identifier) @name category: (_)) @scope
(class_implementation . (identifier) @name category: (_)) @scope
(protocol_declaration . (identifier) @name) @definition.interface
(method_definition (identifier) @name) @definition.function

(class_interface
  . (identifier) @owner
  superclass: (identifier) @name) @relation.inherits
(class_interface
  . (identifier) @owner
  (parameterized_arguments (type_name (type_identifier) @name) @relation.implements))

; `[self stop]`, `[Runner shared]`, `[[x y] z]`.
(message_expression receiver: (identifier) @owner method: (identifier) @name) @reference.call
(message_expression receiver: (_) @receiver method: (identifier) @name) @reference.call

(module_import path: (identifier) @path) @import
