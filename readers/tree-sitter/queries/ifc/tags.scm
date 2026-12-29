; IFC(STEP 물리 파일, ISO 10303-21). 이름은 인스턴스 번호(#100) — 파일 안 다른 인스턴스가 이 번호로 가리킨다.
; 정의 — 첫 값이 GlobalId 꼴인 인스턴스(IfcRoot 갈래: 프로젝트 · 공간 · 요소 · 타입 · 속성 묶음)만.
; GlobalId 꼴 = 첫 글자 0~3 인 22 글자(128 비트를 22 글자로 줄여 첫 글자는 2 비트뿐). 첫 글자를 안 보면
; 22 글자 이름(IFCPROFILEPROPERTIES 의 'Pset_ProfileMechanical')이 섞인다. 첫 글자 0~3 인 22 글자 이름은 여전히 못 가른다.
; 점 · 선 · 면 같은 기하 인스턴스(GlobalId 없음)와 관계(IFCREL…)는 수가 많고 뜻이 적어 뺀다.
; 프로젝트 · 공간 구조 → module
((entity_instance (instance_id) @name (entity_name) @_e
   (parameter_list (parameter_sequence . (parameter (string) @_g)))) @def.module
  (#match? @_g "^'[0-3][0-9A-Za-z_$]{21}'$")
  (#match? @_e "^IFC(PROJECT|PROJECTLIBRARY|SITE|BUILDING|BUILDINGSTOREY|SPACE|SPATIALZONE|EXTERNALSPATIALELEMENT|FACILITY|FACILITYPART|FACILITYPARTCOMMON|BRIDGE|BRIDGEPART|ROAD|ROADPART|RAILWAY|RAILWAYPART|MARINEFACILITY|MARINEPART)$"))
; 타입 객체(IFCWALLTYPE …) → type
((entity_instance (instance_id) @name (entity_name) @_e
   (parameter_list (parameter_sequence . (parameter (string) @_g)))) @def.type
  (#match? @_g "^'[0-3][0-9A-Za-z_$]{21}'$")
  (#match? @_e "^IFC[A-Z0-9_]*TYPE$")
  (#not-match? @_e "^IFCREL"))
; 그 밖의 GlobalId 인스턴스(요소 · 속성 묶음 · 일정 …) → const
((entity_instance (instance_id) @name (entity_name) @_e
   (parameter_list (parameter_sequence . (parameter (string) @_g)))) @def.const
  (#match? @_g "^'[0-3][0-9A-Za-z_$]{21}'$")
  (#not-match? @_e "^IFC(REL|PROJECT$|PROJECTLIBRARY$|SITE$|BUILDING$|BUILDINGSTOREY$|SPACE$|SPATIALZONE$|EXTERNALSPATIALELEMENT$|FACILITY$|FACILITYPART$|FACILITYPARTCOMMON$|BRIDGE$|BRIDGEPART$|ROAD$|ROADPART$|RAILWAY$|RAILWAYPART$|MARINEFACILITY$|MARINEPART$)")
  (#not-match? @_e "^IFC[A-Z0-9_]*TYPE$"))

; 가리킴 — 바깥 파일을 적는 자리의 상대 경로 글(주소 http: · 드라이브 C: · 빈 글은 뺀다. 저장소에 없으면 줄이 없다)
; IfcImageTexture 의 URLReference(마지막 값)
((entity_instance (entity_name) @_e
   (parameter_list (parameter_sequence (parameter (string) @path) .))) @import
  (#eq? @_e "IFCIMAGETEXTURE")
  (#match? @path "^'([.][.]?/)*([A-Za-z0-9_. -]+/)*[A-Za-z0-9_][A-Za-z0-9_. -]*[.][A-Za-z0-9]+'$")
  (#not-match? @path "^'[A-Za-z][A-Za-z0-9+.-]*:"))
; IfcDocumentReference · IfcLibraryReference · IfcClassificationReference · IfcExternallyDefined… 의 Location(첫 값)
((entity_instance (entity_name) @_e
   (parameter_list (parameter_sequence . (parameter (string) @path)))) @import
  (#match? @_e "^IFC((DOCUMENT|LIBRARY|CLASSIFICATION)REFERENCE|EXTERNALLYDEFINED[A-Z]+|EXTERNALREFERENCE)$")
  (#match? @path "^'([.][.]?/)*([A-Za-z0-9_. -]+/)*[A-Za-z0-9_][A-Za-z0-9_. -]*[.][A-Za-z0-9]+'$")
  (#not-match? @path "^'[A-Za-z][A-Za-z0-9+.-]*:"))
