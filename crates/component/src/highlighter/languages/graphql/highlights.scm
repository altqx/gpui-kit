(comment) @comment

(string_value) @string

[
  (int_value)
  (float_value)
] @number

(boolean_value) @boolean

[
  (null_value)
  (enum_value)
  (directive_location)
] @constant

(variable) @variable

(field
  (name) @property)
(alias
  (name) @property)
(field_definition
  (name) @property)
(input_value_definition
  (name) @property)
(argument
  (name) @property)
(object_field
  (name) @property)

(named_type) @type
(scalar_type_definition
  (name) @type)
(object_type_definition
  (name) @type)
(interface_type_definition
  (name) @type)
(union_type_definition
  (name) @type)
(enum_type_definition
  (name) @type)
(input_object_type_definition
  (name) @type)
(scalar_type_extension
  (name) @type)
(object_type_extension
  (name) @type)
(interface_type_extension
  (name) @type)
(union_type_extension
  (name) @type)
(enum_type_extension
  (name) @type)
(input_object_type_extension
  (name) @type)

(operation_definition
  (name) @function)
(fragment_name) @function

(directive
  "@" @attribute
  (name) @attribute)
(directive_definition
  "@" @attribute
  (name) @attribute)

[
  "query"
  "mutation"
  "subscription"
  "fragment"
  "on"
  "schema"
  "extend"
  "scalar"
  "type"
  "interface"
  "union"
  "enum"
  "input"
  "directive"
  "repeatable"
  "implements"
] @keyword

[
  "="
  "|"
  "&"
  "!"
  "..."
] @operator

[
  "("
  ")"
  "["
  "]"
  "{"
  "}"
] @punctuation.bracket

[
  ":"
  (comma)
] @punctuation.delimiter
