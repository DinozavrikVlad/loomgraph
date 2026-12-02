(create_table (object_reference name: (identifier) @name)) @definition.type
(create_view (object_reference name: (identifier) @name)) @definition.type
(create_materialized_view (object_reference name: (identifier) @name)) @definition.type
(create_function (object_reference name: (identifier) @name)) @definition.function

(relation (object_reference name: (identifier) @name) @reference.read)
(from (object_reference name: (identifier) @name) @reference.read)
(alter_table (object_reference name: (identifier) @name) @reference.read)
(insert (object_reference name: (identifier) @name) @reference.read)
(create_index (object_reference name: (identifier) @name) @reference.read)
(create_trigger (object_reference name: (identifier) @name) @reference.read)
(constraint (object_reference name: (identifier) @name) @reference.read)
(column_definition (object_reference name: (identifier) @name) @reference.read)
; `REFERENCES t ON DELETE …` without a column list is an error to the grammar
(ERROR (keyword_references) . (object_reference name: (identifier) @name) @reference.read)

(invocation (object_reference name: (identifier) @name)) @reference.call
