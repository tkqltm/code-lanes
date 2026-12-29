; 정의 — 파일의 첫 함수만 밖에서 부를 수 있다(파일 이름 = 함수 이름). 뒤 함수 · 안 함수는 그 파일 것
(source_file . (comment)* . (function_definition name: (identifier) @name) @def.function)
(function_definition name: (identifier) @name) @def.const @listed
(class_definition name: (identifier) @name) @def.class
(class_definition name: (identifier) @name (superclasses (property_name (identifier) @base))) @def.class
(class_definition (methods (function_definition name: (identifier) @name) @def.function))
; 매개변수 · 돌려주는 값 · 대입한 변수 · 되풀이 변수 — x(2) 같은 색인을 함수 부름으로 잇지 않게 그 파일 이름으로 가린다
(function_arguments arguments: (identifier) @name @def.const)
(function_output (identifier) @name @def.const)
(function_output (multioutput_variable (identifier) @name @def.const))
(assignment left: (identifier) @name @def.const)
(assignment left: (multioutput_variable (identifier) @name @def.const))
(iterator . (identifier) @name @def.const)
(global_operator (identifier) @name @def.const)
(persistent_operator (identifier) @name @def.const)

; 부름 — f(x) · obj.m(x) · 명령꼴 f x
(function_call name: (identifier) @name) @call
(field_expression object: (identifier) @recv field: (function_call name: (identifier) @name)) @call
(command (command_name) @name) @call
; 매틀랩 · 도구 상자에도 있는 이름 — 저장소에 사본(private/strsplit.m)이 하나 있어도 부른 것이 그것인지 내장인지 모른다. 짐작까지만
((function_call name: (identifier) @unsure)
  (#any-of? @unsure "strsplit" "strjoin" "strtrim" "contains" "startsWith" "endsWith" "isstring" "isrow" "iscolumn" "isfolder" "isfile" "inputParser" "validatestring" "print" "verLessThan" "histcounts" "narginchk" "nargoutchk" "cell2mat" "num2str" "mat2str" "ismember" "bsxfun" "repmat" "linspace" "circshift" "interp1" "nanmean" "nanmax" "nanmin" "nansum" "nanstd" "nanmedian" "padarray" "imresize" "rgb2gray" "imread" "imshow" "hist" "median" "mode" "corr" "cov" "pdist" "pdist2" "squareform" "quantile" "prctile" "normpdf" "randsample" "datestr" "jsondecode" "jsonencode" "regexp" "textscan" "fieldnames" "getfield" "setfield" "unique" "sum" "mean" "std" "var" "norm" "size" "length" "numel" "zeros" "ones" "disp" "plot"))
((command (command_name) @unsure) (#any-of? @unsure "print" "disp" "plot" "hist"))
