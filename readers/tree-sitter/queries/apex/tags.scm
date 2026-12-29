; 정의
(class_declaration name: (identifier) @name) @def.class
(class_declaration name: (identifier) @name superclass: (superclass [(type_identifier) (scoped_type_identifier) (generic_type)] @base)) @def.class
(class_declaration name: (identifier) @name interfaces: (interfaces (type_list [(type_identifier) (scoped_type_identifier) (generic_type)] @base))) @def.class
(interface_declaration name: (identifier) @name) @def.interface
(interface_declaration name: (identifier) @name (extends_interfaces (type_list [(type_identifier) (scoped_type_identifier) (generic_type)] @base))) @def.interface
(enum_declaration name: (identifier) @name) @def.class
(method_declaration name: (identifier) @name parameters: (formal_parameters) @args) @def.method
(constructor_declaration name: (identifier) @name parameters: (formal_parameters) @args) @def.method
; 트리거는 이름으로 부를 수 없다 — 얼개에만 낸다
(trigger_declaration name: (identifier) @name) @def.module

; 부름
(method_invocation !object name: (identifier) @name arguments: (argument_list) @args) @call
; 받는 쪽이 있는 부름. @recv.type = 타입 이름 자리 — 저장소에 그 이름 클래스가 있을 때만 잇고, 없으면 같은 이름 메서드 하나(unique-method)로 넘기지 않는다.
; 그렇게 보는 것: (1) Apex 표준 이름공간 · 클래스(System.debug · Database.query · Test.startTest). 변수와 겹치기 쉬운 이름은 큰 글자로 시작한 것만
; (2) 표준 타입 메서드 이름(put · get · add · getSObjectType …)을 부름 결과 · 필드 · 배열 원소 · 큰 글자 이름에 부른 것.
; 작은 글자 변수에 부른 것은 (2)로 보지 않는다 — 적어 둔 변수 타입으로 찾는 길(typed-var)이 함께 막히므로
((method_invocation object: (identifier) @recv.type name: (identifier) @name arguments: (argument_list) @args) @call
  (#match? @recv.type "^((?i:system|database|test|math|string|json|limits|userinfo|schema|apexpages|messaging|encodingutil|crypto|eventbus)|Date|Datetime|DateTime|Time|Trigger|Http|Url|URL|Blob|Integer|Decimal|Double|Long|Id|List|Set|Map|Type|Label|Site|Network|ConnectApi|Auth|Cache|Security|Approval|Search|Flow|Boolean|Assert|Datacloud|Metadata|Matcher|Pattern|UUID|Formula|Reports|Dom|Canvas|Support|Compression|DomainCreator|FeatureManagement|Packaging|Version|TimeZone|UserManagement|BusinessHours|Quiddity)([.(]|$)"))
((method_invocation object: (identifier) @recv.type name: (identifier) @name arguments: (argument_list) @args) @call
  (#not-match? @recv.type "^((?i:system|database|test|math|string|json|limits|userinfo|schema|apexpages|messaging|encodingutil|crypto|eventbus)|Date|Datetime|DateTime|Time|Trigger|Http|Url|URL|Blob|Integer|Decimal|Double|Long|Id|List|Set|Map|Type|Label|Site|Network|ConnectApi|Auth|Cache|Security|Approval|Search|Flow|Boolean|Assert|Datacloud|Metadata|Matcher|Pattern|UUID|Formula|Reports|Dom|Canvas|Support|Compression|DomainCreator|FeatureManagement|Packaging|Version|TimeZone|UserManagement|BusinessHours|Quiddity)([.(]|$)")
  (#match? @recv.type "^[A-Z]")
  (#match? @name "^(?i)(add|addAll|clear|clone|contains|containsKey|get|isEmpty|iterator|keySet|put|putAll|remove|set|size|sort|values|hasNext|next|equals|hashCode|toString|compareTo|getSObjectType|getSObject|getSObjects|getDescribe|format|valueOf|getName|getType|getMessage|split|startsWith|endsWith|substring|indexOf|toLowerCase|toUpperCase|trim|length|join)$"))
((method_invocation object: (identifier) @recv name: (identifier) @name arguments: (argument_list) @args) @call
  (#not-match? @recv "^((?i:system|database|test|math|string|json|limits|userinfo|schema|apexpages|messaging|encodingutil|crypto|eventbus)|Date|Datetime|DateTime|Time|Trigger|Http|Url|URL|Blob|Integer|Decimal|Double|Long|Id|List|Set|Map|Type|Label|Site|Network|ConnectApi|Auth|Cache|Security|Approval|Search|Flow|Boolean|Assert|Datacloud|Metadata|Matcher|Pattern|UUID|Formula|Reports|Dom|Canvas|Support|Compression|DomainCreator|FeatureManagement|Packaging|Version|TimeZone|UserManagement|BusinessHours|Quiddity)([.(]|$)")
  (#match? @recv "^[^A-Z]"))
((method_invocation object: (identifier) @recv name: (identifier) @name arguments: (argument_list) @args) @call
  (#not-match? @recv "^((?i:system|database|test|math|string|json|limits|userinfo|schema|apexpages|messaging|encodingutil|crypto|eventbus)|Date|Datetime|DateTime|Time|Trigger|Http|Url|URL|Blob|Integer|Decimal|Double|Long|Id|List|Set|Map|Type|Label|Site|Network|ConnectApi|Auth|Cache|Security|Approval|Search|Flow|Boolean|Assert|Datacloud|Metadata|Matcher|Pattern|UUID|Formula|Reports|Dom|Canvas|Support|Compression|DomainCreator|FeatureManagement|Packaging|Version|TimeZone|UserManagement|BusinessHours|Quiddity)([.(]|$)")
  (#match? @recv "^[A-Z]")
  (#not-match? @name "^(?i)(add|addAll|clear|clone|contains|containsKey|get|isEmpty|iterator|keySet|put|putAll|remove|set|size|sort|values|hasNext|next|equals|hashCode|toString|compareTo|getSObjectType|getSObject|getSObjects|getDescribe|format|valueOf|getName|getType|getMessage|split|startsWith|endsWith|substring|indexOf|toLowerCase|toUpperCase|trim|length|join)$"))
(method_invocation object: [(this) (super) (parenthesized_expression)] @recv name: (identifier) @name arguments: (argument_list) @args) @call
((method_invocation object: [(method_invocation) (field_access) (java_field_access) (array_access)] @recv.type name: (identifier) @name arguments: (argument_list) @args) @call
  (#match? @recv.type "^((?i:system|database|test|math|string|json|limits|userinfo|schema|apexpages|messaging|encodingutil|crypto|eventbus)|Date|Datetime|DateTime|Time|Trigger|Http|Url|URL|Blob|Integer|Decimal|Double|Long|Id|List|Set|Map|Type|Label|Site|Network|ConnectApi|Auth|Cache|Security|Approval|Search|Flow|Boolean|Assert|Datacloud|Metadata|Matcher|Pattern|UUID|Formula|Reports|Dom|Canvas|Support|Compression|DomainCreator|FeatureManagement|Packaging|Version|TimeZone|UserManagement|BusinessHours|Quiddity)([.(]|$)"))
((method_invocation object: [(method_invocation) (field_access) (java_field_access) (array_access)] @recv.type name: (identifier) @name arguments: (argument_list) @args) @call
  (#not-match? @recv.type "^((?i:system|database|test|math|string|json|limits|userinfo|schema|apexpages|messaging|encodingutil|crypto|eventbus)|Date|Datetime|DateTime|Time|Trigger|Http|Url|URL|Blob|Integer|Decimal|Double|Long|Id|List|Set|Map|Type|Label|Site|Network|ConnectApi|Auth|Cache|Security|Approval|Search|Flow|Boolean|Assert|Datacloud|Metadata|Matcher|Pattern|UUID|Formula|Reports|Dom|Canvas|Support|Compression|DomainCreator|FeatureManagement|Packaging|Version|TimeZone|UserManagement|BusinessHours|Quiddity)([.(]|$)")
  (#not-match? @recv.type "^this[.]")
  (#match? @name "^(?i)(add|addAll|clear|clone|contains|containsKey|get|isEmpty|iterator|keySet|put|putAll|remove|set|size|sort|values|hasNext|next|equals|hashCode|toString|compareTo|getSObjectType|getSObject|getSObjects|getDescribe|format|valueOf|getName|getType|getMessage|split|startsWith|endsWith|substring|indexOf|toLowerCase|toUpperCase|trim|length|join)$"))
((method_invocation object: [(method_invocation) (field_access) (java_field_access) (array_access)] @recv name: (identifier) @name arguments: (argument_list) @args) @call
  (#not-match? @recv "^((?i:system|database|test|math|string|json|limits|userinfo|schema|apexpages|messaging|encodingutil|crypto|eventbus)|Date|Datetime|DateTime|Time|Trigger|Http|Url|URL|Blob|Integer|Decimal|Double|Long|Id|List|Set|Map|Type|Label|Site|Network|ConnectApi|Auth|Cache|Security|Approval|Search|Flow|Boolean|Assert|Datacloud|Metadata|Matcher|Pattern|UUID|Formula|Reports|Dom|Canvas|Support|Compression|DomainCreator|FeatureManagement|Packaging|Version|TimeZone|UserManagement|BusinessHours|Quiddity)([.(]|$)")
  (#match? @recv "^this[.]"))
((method_invocation object: [(method_invocation) (field_access) (java_field_access) (array_access)] @recv name: (identifier) @name arguments: (argument_list) @args) @call
  (#not-match? @recv "^((?i:system|database|test|math|string|json|limits|userinfo|schema|apexpages|messaging|encodingutil|crypto|eventbus)|Date|Datetime|DateTime|Time|Trigger|Http|Url|URL|Blob|Integer|Decimal|Double|Long|Id|List|Set|Map|Type|Label|Site|Network|ConnectApi|Auth|Cache|Security|Approval|Search|Flow|Boolean|Assert|Datacloud|Metadata|Matcher|Pattern|UUID|Formula|Reports|Dom|Canvas|Support|Compression|DomainCreator|FeatureManagement|Packaging|Version|TimeZone|UserManagement|BusinessHours|Quiddity)([.(]|$)")
  (#not-match? @recv "^this[.]")
  (#not-match? @name "^(?i)(add|addAll|clear|clone|contains|containsKey|get|isEmpty|iterator|keySet|put|putAll|remove|set|size|sort|values|hasNext|next|equals|hashCode|toString|compareTo|getSObjectType|getSObject|getSObjects|getDescribe|format|valueOf|getName|getType|getMessage|split|startsWith|endsWith|substring|indexOf|toLowerCase|toUpperCase|trim|length|join)$"))
; new Foo().m() — 만든 것의 타입이 받는 쪽이다(타입 이름 자리: 저장소에 없으면 멈춘다)
(method_invocation object: (object_creation_expression type: [(type_identifier) (scoped_type_identifier)] @recv.type) name: (identifier) @name arguments: (argument_list) @args) @call
(method_invocation object: (object_creation_expression type: (generic_type [(type_identifier) (scoped_type_identifier)] @recv.type)) name: (identifier) @name arguments: (argument_list) @args) @call
(object_creation_expression type: [(type_identifier) (scoped_type_identifier)] @name arguments: (argument_list) @args) @new
(object_creation_expression type: (generic_type [(type_identifier) (scoped_type_identifier)] @name)) @new

; 변수 타입(배열은 넣지 않는다 — Foo[] 의 size() 는 Foo 의 것이 아니다)
(local_variable_declaration type: [(type_identifier) (scoped_type_identifier) (generic_type)] @type declarator: (variable_declarator name: (identifier) @name)) @var
(field_declaration type: [(type_identifier) (scoped_type_identifier) (generic_type)] @type declarator: (variable_declarator name: (identifier) @name)) @var
(formal_parameter type: [(type_identifier) (scoped_type_identifier) (generic_type)] @type name: (identifier) @name) @var
(enhanced_for_statement type: [(type_identifier) (scoped_type_identifier) (generic_type)] @type name: (identifier) @name) @var
(when_sobject_type (type_identifier) @type (identifier) @name) @var
