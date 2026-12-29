; 모듈
(ModuleDefinition (ModuleIdentifier (modulereference) @name)) @def.module @listed

; 정의
(TypeAssignment "typereference" @name) @def.type
(ValueSetTypeAssignment "typereference" @name) @def.type
(ObjectSetAssignment "objectsetreference" @name) @def.type
(ObjectClassAssignment "objectclassreference" @name) @def.class
(ObjectAssignment "objectreference" @name) @def.const @listed
(ValueAssignment "valuereference" @name) @def.const @listed
(XMLValueAssignment "valuereference" @name) @def.const @listed

; 타입 · 클래스 · 객체 모음 쓰기
(DefinedType "typereference" @name) @new
(DefinedType (ExternalTypeReference (modulereference) @recv "typereference" @name)) @new
(DefinedObjectClass "objectclassreference" @name) @new
(DefinedObjectClass (ExternalObjectClassReference (modulereference) @recv "objectclassreference" @name)) @new
(DefinedObjectSet (objectsetreference) @name) @new
(DefinedObjectSet (ExternalObjectSetReference (modulereference) @recv (objectsetreference) @name)) @new

; 값 · 객체 쓰기
(DefinedValue . (valuereference) @name) @call
(DefinedValue (modulereference) @recv (valuereference) @name) @call
(ObjIdComponents . (valuereference) @name) @call
(ObjIdComponents (modulereference) @recv (valuereference) @name) @call
(DefinedObject (objectreference) @name) @call
(DefinedObject (ExternalObjectReference (modulereference) @recv (objectreference) @name)) @call

; 가져오기 — IMPORTS a, B FROM 모듈. 가져오기 줄은 FROM 뒤 모듈 이름 자리(긴 목록의 첫 이름 줄이 아니라)
; 읽개는 가져온 이름을 파일 전체에 편다. 그래서 고른 이름(@item)은 모듈이 하나뿐인 파일에서만 단다 —
; 모듈이 여럿이면 한 모듈의 IMPORTS 가 옆 모듈 이름에 잘못 붙는다(M1 의 X FROM Mod-A 가 M2 의 X FROM Mod-B 에 덮여 틀린 확실 줄).
; "하나뿐" = 앞 주석 뒤 첫 자식이면서 마지막 자식. END 뒤에 주석이 있으면 고른 이름을 달지 않는다(줄이 빠질 뿐 틀리지 않는다):
; 이 패턴 뒤에 형제(주석)를 더 두면 고른 이름마다 상태가 남아 큰 파일(rrc 13208 줄)에서 20 초를 넘긴다(12-15 잼).
(source_file
  . [(line_comment) (block_comment)]* .
  (ModuleDefinition (ModuleBody (Imports (SymbolsFromModule (SymbolList (Symbol (PossiblyParameterizedReference (Reference) @item))) (GlobalModuleReference (modulereference) @module) @import))))
  .)
; 위 패턴이 안 맞는 파일(뒤에 형제가 있거나 앞에 모듈이 있는 모듈)은 모듈 줄(import-module)만 — FROM 모듈 이름은 어느 모듈에서 썼든
; 같은 파일을 가리킨다. 위 패턴과 겹치게 두면 고른 이름 없는 가져오기가 Mod.T 를 qualified 대신 alias 로 바꾼다(fixture 11 · 12 줄).
(source_file
  (ModuleDefinition (ModuleBody (Imports (SymbolsFromModule (GlobalModuleReference (modulereference) @module) @import))))
  (_))
(source_file
  (ModuleDefinition)
  (ModuleDefinition (ModuleBody (Imports (SymbolsFromModule (GlobalModuleReference (modulereference) @module) @import)))))
