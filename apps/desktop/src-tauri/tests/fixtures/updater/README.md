# 업데이터 시험 파일

`updater::tests` 가 가짜 HTTP 서버로 내주는 파일이다. 앱의 실제 업데이터 키와 관계없는 **시험 전용** 키로 서명했고, 그
비밀키는 저장소에 두지 않는다(다시 만들 때는 새 키를 만들고 세 파일을 함께 바꾼다).

- `update.bin`: 업데이트 파일 대신 쓰는 짧은 글(앱 번들이 아니다. 시험은 받기와 서명 확인까지만 하고 설치하지 않는다).
- `update.bin.sig`: `tauri signer sign --app-version 99.0.0` 으로 만든 서명(base64). 서명한 판이 신뢰 주석에 든다.
- `test-key.pub`: 시험 키의 공개키(base64).

다시 만드는 법(빈 암호):

```bash
pnpm --dir apps/desktop/ui tauri signer generate --ci -p "" -w <임시 폴더>/test.key
pnpm --dir apps/desktop/ui tauri signer sign -f <임시 폴더>/test.key -p "" --app-version 99.0.0 "$PWD/apps/desktop/src-tauri/tests/fixtures/updater/update.bin"
cp <임시 폴더>/test.key.pub apps/desktop/src-tauri/tests/fixtures/updater/test-key.pub
```
