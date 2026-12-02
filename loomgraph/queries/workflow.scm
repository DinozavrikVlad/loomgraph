; Each job is a node; a step's run command is read like an npm script's.
(block_mapping_pair
  key: (flow_node (plain_scalar (string_scalar) @owner))
  value: (block_node
    (block_mapping
      (block_mapping_pair key: (flow_node (plain_scalar (string_scalar) @name))) @definition.script))
  (#eq? @owner "jobs"))
(block_mapping_pair
  key: (flow_node (plain_scalar (string_scalar) @_run))
  value: [(block_node (block_scalar)) (flow_node)] @path
  (#eq? @_run "run")) @import.run
