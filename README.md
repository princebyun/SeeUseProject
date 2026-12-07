# UsagePulse

Claude와 Gemini 구독 사용량(쿼터)을 실시간으로 보여주는 **Windows 데스크톱 앱**과 **Android 앱**입니다.
여러 계정(예: `Personal`, `Work`)을 따로 연결해, 5시간·주간 한도를 얼마나 썼는지와 언제 초기화되는지를 한눈에 확인할 수 있습니다.

- **서버 없음**: 각 기기가 사용자 본인의 인증 정보로 Claude · Google 엔드포인트에 직접 요청합니다. 자체 서버, 원격 DB, 동기화 서비스가 없습니다.
- **계정별 암호화 저장**: 인증 정보는 OS 보안 저장소(Windows 자격 증명 관리자, Android Keystore)에 계정마다 따로 저장합니다.
- [usage.day](https://usage.day/)에서 아이디어를 얻었습니다.

> Anthropic, Google과 관계없는 개인 프로젝트입니다. 사용량 조회에 공개 문서가 없는 내부 API를 쓰므로, 서비스 쪽 변경에 따라 동작이 달라질 수 있습니다.

## 주요 기능

### 공통 (Windows · Android 동일 규칙)
- **Claude**: 5시간 세션, 7일 주간(전체 모델), 모델별 주간(Opus · Sonnet), Extra usage 사용률
- **Gemini**: 모델·등급별(Pro, Flash 등) 사용률과 초기화 시각
- 초기화 일시와 남은 시간 표시 (`오늘 오후 4:30 (1h 42m 후)`), 짧게 보기 전환 (`12/11(금) 10:00` ↔ `3d 22h`)
- `사용한 %` ↔ `남은 %` 전환
- **Pace Marker**: 주기 경과 시간 대비 사용량을 막대 위 눈금으로 표시
- 색상 기준(사용한 % 기준): 70% 미만 안정, 70% 이상 주의, 85% 이상 위험

공통 규칙의 기준 문서는 [shared/UI_DATA_SPEC.md](shared/UI_DATA_SPEC.md)이며, 두 앱은 같은 테스트 벡터로 결과가 일치하는지 검증합니다.

### Windows
- 계정 연결: Claude Code(`~/.claude`) · Gemini CLI(`~/.gemini`) 로그인 정보 자동 가져오기, claude.ai 웹 로그인, Google 계정 로그인(기본 브라우저)
- Claude Code · Gemini CLI 로컬 로그 분석: 오늘/최근 7일 토큰 사용량 (모델별 input · output · cache · thinking)
- API로 썼다면 얼마였을지 환산한 비용 (`$ USD` / `₩ KRW`, 일·주·월)과 구독 대비 ROI 배수 (단가·환율 직접 수정 가능)
- 항상 위에 떠 있는 반투명 플로팅 위젯 (간단 바 ↔ 카드, 투명도 조절, `Ctrl+Shift+U` 클릭 통과 잠금)
- 사용률 %가 표시되는 시스템 트레이 아이콘과 메뉴

### Android (8.0 이상)
- 계정 연결: claude.ai 웹 로그인(앱 내 WebView), Google 계정 로그인(Chrome Custom Tabs)
- 상태 표시줄 실시간 % 아이콘 (최고 사용률 1개 또는 Claude + Gemini 2개)
- 홈 화면 위젯: 2x1 간단 위젯, 4x2 상세 위젯
- 70% · 85% 도달 알림, 한도 초기화 알림

## 저장소 구조

```text
SeeUseProject/
├── apps/
│   ├── windows/            # Tauri 2 + Rust + React 19 + TypeScript + Tailwind CSS
│   │   ├── src/            # 화면 (core: 공통 계산 로직, components, hooks, services, types)
│   │   └── src-tauri/      # Rust 백엔드 (auth, providers, tokens, vault, storage, tray, widget)
│   └── android/            # Kotlin + Jetpack Compose + Jetpack Glance
│       └── app/src/main/java/com/usagepulse/android/
│                           # core, data, auth, service, widget, notification, ui
├── shared/
│   ├── UI_DATA_SPEC.md     # 공통 데이터 모델과 표시 규칙 (초기화 시각, Pace, 70%/85%)
│   ├── PROVIDER_SPECS.md   # Claude · Gemini 인증 흐름과 API 명세
│   └── pricing.json        # 모델별 단가와 구독 요금표
├── AGENTS.md               # 아키텍처와 개발 규칙
├── TASKS.md                # 작업 목록과 진행 상태
└── HANDOFF.md              # 현재 작업 인계 상태
```

## 빌드와 테스트

```powershell
git clone https://github.com/princebyun/SeeUseProject.git
```

### Windows 앱 (`apps/windows`)
준비물: Node.js 24+, pnpm 10+, Rust 1.91+ (MSVC 툴체인), WebView2 런타임 (Windows 10/11에 기본 포함)

```powershell
cd apps/windows
pnpm install
pnpm tauri dev                                    # 개발 모드 실행
pnpm typecheck; pnpm test                         # 타입 검사 + 화면 테스트
cargo test --manifest-path src-tauri/Cargo.toml   # Rust 테스트
pnpm tauri build --bundles nsis                   # 설치 파일 만들기
```

- 설치 파일: `apps/windows/src-tauri/target/release/bundle/nsis/UsagePulse_<버전>_x64-setup.exe`
- 설치 없이 실행하는 파일: `apps/windows/src-tauri/target/release/usagepulse-windows.exe`

### Android 앱 (`apps/android`)
준비물: JDK 17, Android SDK (platform 36, build-tools 36.0.0). Gradle은 저장소에 포함된 wrapper를 씁니다.

```powershell
cd apps/android
.\gradlew.bat testDebugUnitTest              # 단위 테스트
.\gradlew.bat assembleDebug assembleRelease  # APK 만들기
```

- APK: `apps/android/app/build/outputs/apk/debug/`, `apps/android/app/build/outputs/apk/release/`
- release APK는 바로 설치해 볼 수 있도록 debug 키로 서명됩니다. 스토어 배포용이 아닙니다.
- macOS · Linux에서는 `./gradlew`를 씁니다.

빌드 결과물과 `releases/` 폴더는 저장소에 올리지 않습니다 (`.gitignore`).

## 보안과 개인정보
- 요청은 Claude(`claude.ai`, `api.anthropic.com`)와 Google 엔드포인트로만 갑니다. 사용 기록이나 인증 정보를 다른 곳으로 보내지 않습니다.
- 세션 쿠키와 토큰은 계정별로 OS 보안 저장소에 암호화해 두며, 로그나 화면에 출력하지 않습니다.
- Google 로그인은 Gemini CLI가 공개 배포하는 설치형 앱(Desktop) OAuth 클라이언트를 기본으로 씁니다. 소스에 들어 있는 이 클라이언트의 `client_secret`은 Google 정책상 비밀로 취급되지 않는 공개 값입니다 ([Google 문서](https://developers.google.com/identity/protocols/oauth2#installed)). Windows에서는 환경 변수 `USAGEPULSE_GOOGLE_CLIENT_ID` · `USAGEPULSE_GOOGLE_CLIENT_SECRET`로 다른 클라이언트를 쓸 수 있습니다.

## 문제 해결
- **Windows에서 `네트워크 연결 실패`가 뜰 때**: 회사 PC의 보안 프로그램(방화벽)이 서명되지 않은 실행 파일의 인터넷 연결을 막는 경우가 있습니다. 보안 담당자에게 UsagePulse 실행 파일의 인터넷 허용을 요청하세요.
- **Android에서 Google 로그인 후**: 브라우저 탭에 "UsagePulse 인증 완료"가 뜨면 탭을 닫아 앱으로 돌아가세요. 3분 안에 로그인을 마치지 않으면 다시 시도해야 합니다.

## 개발 방식
Claude Opus 5.5와 Gemini 4 Carbon이 번갈아 이어서 개발하는 릴레이 방식으로 만들었습니다.
- 규칙과 아키텍처: [AGENTS.md](AGENTS.md)
- 작업 목록과 진행 상태: [TASKS.md](TASKS.md)
- 현재 인계 상태: [HANDOFF.md](HANDOFF.md)

작업 하나를 마칠 때마다 빌드·테스트를 통과시킨 뒤 커밋 하나로 남깁니다.
