# D-01 MVP 대상 플랫폼

- 상태: 확정 (2026-10-09). 「처음부터 함께 지원」은 [D-40](d-40-defer-windows-support.md)으로 일부 대체됨(MVP 로드맵 1~9단계는 macOS만, Windows 지원은 9단계 뒤 모바일 앱과 함께)

## 결정

MVP는 macOS(Apple Silicon)와 Windows(NVIDIA GPU)를 처음부터 함께 지원한다.

## 영향

- 텍스트 입력, 포커스 앱 감지, 권한 안내를 두 OS에서 모두 구현하고 검증한다(D-11).
- GPU 가속은 macOS Metal, Windows Vulkan을 기본으로 한다. Windows CUDA는 지연 비교 후 선택한다([D-04](d-04-handy-reuse.md)).
- 평가 세트는 두 환경에서 같은 결과가 나오는지 확인한다(D-14).
- Linux는 MVP 범위가 아니다.
