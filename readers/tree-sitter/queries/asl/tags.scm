; ASL(ACPI Source Language). 이름은 name_string 안 name_path 를 잡는다 — 앞의 \ (뿌리) · ^ (위로) 는 떼고,
; \_SB.PCI0.FOO 처럼 . 로 이은 이름은 마지막 조각이 이름, 앞은 담는 곳이 된다.

; 정의 — Method · Function 은 함수, Device · Processor · ThermalZone · PowerResource 는 안에 정의를 담는 것
(method_term method_name: (name_string (name_path) @name)) @def.function
(function_term function_name: (name_string (name_path) @name)) @def.function
(device_term device_name: (name_string (name_path) @name)) @def.class
(processor_term processor_name: (name_string (name_path) @name)) @def.class
(thermal_zone_term thermal_zone_name: (name_string (name_path) @name)) @def.class
(power_res_term resource_name: (name_string (name_path) @name)) @def.class

; 값 이름 — Name · OperationRegion · DataTableRegion · Mutex · Event · Alias · CreateXField · Field 안 이름
(name_term object_name: (name_string (name_path) @name)) @def.const
(op_region_term region_name: (name_string (name_path) @name)) @def.const
(data_region_term region_name: (name_string (name_path) @name)) @def.const
(mutex_term mutex_name: (name_string (name_path) @name)) @def.const
(event_term event_name: (name_string (name_path) @name)) @def.const
(alias_term alias_object: (name_string (name_path) @name)) @def.const
(create_bit_field_term bit_field_name: (name_string (name_path) @name)) @def.const
(create_byte_field_term byte_field_name: (name_string (name_path) @name)) @def.const
(create_word_field_term word_field_name: (name_string (name_path) @name)) @def.const
(create_dword_field_term dword_field_name: (name_string (name_path) @name)) @def.const
(create_qword_field_term qword_field_name: (name_string (name_path) @name)) @def.const
(create_field_term field_name: (name_string (name_path) @name)) @def.const
(field_unit_entry (name_seg) @name) @def.const

; Scope (\_SB.PCI0) { … } — 안의 정의가 이 이름 아래에 든다(자기는 정의가 아니다)
(scope_term location: (name_string (name_path) @name)) @scope

; 부름 — 괄호를 붙여 부른 메서드만(괄호 없는 이름 읽기 · 쓰기, CondRefOf · External 의 이름은 부름이 아니다)
(method_invocation_term (name_string (name_path) @name)) @call

; 가져오기 — Include ("파일") 은 그 자리에 파일 글을 그대로 넣는다
(include_term file_path_name: (string_data (string) @path)) @import
