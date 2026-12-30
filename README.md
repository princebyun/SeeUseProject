# UsagePulse

AI 구독 사용량(쿼터)을 실시간으로 보여주는 **Windows 데스크톱 앱(Claude · Gemini)**과 **Android 앱(Claude 전용)**입니다.
여러 계정(예: `Personal`, `Work`)을 따로 연결해, 5시간·주간 한도를 얼마나 썼는지와 언제 초기화되는지를 한눈에 확인할 수 있습니다.

- **서버 없음**: 각 기기가 사용자 본인의 인증 정보나 로컬 도구로 직접 조회합니다. 자체 서버, 원격 DB, 동기화 서비스가 없습니다.
- **계정별 암호화 저장**: Claude 웹 세션 인증 정보는 OS 보안 저장소(Windows 자격 증명 관리자, Android Keystore)에 계정마다 따로 암호화 저장하며, Windows 로컬 도구 소스(Antigravity · Claude Code CLI · Gemini CLI)는 비밀 값을 별도로 저장하지 않습니다.
- [usage.day](https://usage.day/)에서 아이디어를 얻었습니다.

> Anthropic, Google과 관계없는 개인 프로젝트입니다. 사용량 조회에 공개 문서가 없는 내부 API(Antigravity 로컬 RPC 포함)를 사용하므로, 서비스나 도구 업데이트에 따라 동작이 달라지거나 일시적으로 중단될 수 있습니다.

## 주요 기능

### 공통 (Windows · Android 동일 규칙)
- **Claude (Windows · Android)**: 5시간 세션, 7일 주간(전체 모델), 모델별 주간(Opus · Sonnet), Extra usage 사용률
- **Gemini (Windows 전용)**: 로컬 Antigravity(Gemini `5h` · 주간 한도 및 묶음 한도) 또는 Gemini CLI(`retrieveUserQuota`) 사용률과 초기화 시각
- 초기화 일시와 남은 시간 표시 (`오늘 오후 4:30 (1h 42m 후)`), 짧게 보기 전환 (`12/11(금) 10:00` ↔ `3d 22h`), 갱신 지연 중 이미 지난 리셋은 `리셋 지남` + 원인별 안내(재시도 시각·도구 실행·재로그인)로 구분 표시(카드·위젯·트레이·상태 표시줄 알림 일관 적용)
- 계정별 일시 중지, 다시 로그인, Claude 조직 선택
- `사용한 %` ↔ `남은 %` 전환
- **Pace Marker & 소진 시점 예측**: 주기가 알려진 한도(`5h`, `24h`, `7d`) 막대 위에 경과 시간 대비 사용량 눈금을 표시하며, 소비 속도가 빠를 때(경과 15%·30분 이상) 예상 소진 시각(`이 속도면 HH:MM 소진 (리셋 Xh 전)`)을 함께 안내합니다(주기를 알 수 없는 소스는 생략). 설정에서 표시/숨김 전환 가능 (Windows 상단 `속도 기준선` 버튼, Android 설정 스위치)
- **알림 소음 저감 및 인증 만료 알림**: `70%`(주의)·`85%`(경고) 도달 알림(주기당 1회), `70%` 이상 사용한 한도의 리셋 완료 알림(`7d` 100% 도달 시 `5h` 알림 자동 억제), `claude.ai` 웹 세션 만료 시 1회성 재로그인 알림을 Windows · Android 동일 규칙으로 지원합니다.
- 색상 기준(사용한 % 기준): 70% 미만 안정, 70% 이상 주의, 85% 이상 위험

공통 규칙의 기준 문서는 [shared/UI_DATA_SPEC.md](shared/UI_DATA_SPEC.md)이며, 두 앱은 같은 테스트 벡터로 결과가 일치하는지 검증합니다.

### Windows (`Claude · Gemini`)
- **Claude 연결**: Claude Code(`~/.claude/.credentials.json`) 읽기 전용 연결(매 폴링 시 파일 직접 읽기·토큰 복사/갱신 없음), `claude.ai` 내장 WebView 로그인(요금제 자동 감지), `sessionKey` 직접 입력
  > Claude Code 연결이 쓰는 사용량 API(`/api/oauth/usage`)는 요청 제한(429)이 매우 엄격해 **최소 1분 간격**으로 조회합니다(수동 새로고침 1분 쿨다운, 429 발생 시 `Retry-After`와 1분 중 긴 간격으로 고정 재시도). 더 자주 갱신하려면 `claude.ai` 내장 WebView 로그인으로 연결하세요.
- **Gemini 연결 (Google OAuth 로그인·클라이언트 비밀값 없음)**:
  1. **Antigravity 로컬 조회 (권장)**: PC에 Antigravity가 설치·실행 중이면 **계정 관리 → Antigravity 사용량 연결** 클릭. `127.0.0.1` 로컬 에이전트에서 읽기 전용 `GetUserStatus` · `RetrieveUserQuotaSummary` 2종만 호출해 Gemini `5h` · 주간 한도(및 Pace Marker)를 표시합니다(Antigravity 안의 Claude 모델은 제외, `ClaimBankedQuotaReset` 등 상태 변경 RPC는 호출하지 않음, 자동 업데이트 중 `agy.exe.old.*` 프로세스 지원).
  2. **Gemini CLI 읽기 전용 연결**: `~/.gemini/oauth_creds.json`이 감지되면 **계정 관리 → Gemini CLI 읽기 전용 연결** 클릭. 조회할 때마다 파일을 직접 읽으며, 토큰을 복사하거나 앱에서 갱신하지 않습니다.
  > Antigravity · Claude Code · Gemini CLI가 꺼져 있거나 토큰이 만료되면 마지막으로 확인한 값과 안내 문구(`Antigravity를 실행하면 갱신됩니다` / `Claude Code를 실행하면 갱신됩니다` / `Gemini CLI를 실행하면 갱신됩니다`)를 유지하고, 도구를 다시 실행하면 자동으로 갱신됩니다.
- Claude Code · Gemini CLI 로컬 로그 분석(현재 장비 전용): 오늘 / 이번 주(월~일) / 월별(달력 기준 1일~말일) 토큰 사용량 (모델별 input · output · 5m/1h cache · thinking, 대시보드에서 이전 월 조회 전환 가능, 플로팅 위젯은 당월 고정, 동시 스캔 직렬화 및 손상 캐시·설정 자동 격리 복구 지원)
- API로 썼다면 얼마였을지 환산한 비용 (`$ USD` / `₩ KRW`, 일·주·월)과 구독 대비 ROI 배수 (단가·환율 직접 수정 가능, 단가표에 없는 모델은 `추정 단가`로 표시)
- 항상 위에 떠 있는 반투명 플로팅 위젯 (간단 바 ↔ 카드, 마우스 8방향 크기 조절 및 크기·위치·표시 상태 저장, 투명도 조절, `위치 잠금` 및 `Ctrl+Shift+U` 클릭 투과·이동·크기 잠금)
- 대시보드 상단 자동 갱신 주기 선택 (기본 `30초`, `30초`/`60초`/`3분` 전환, 로컬 소스·토큰 스캔은 선택 주기 연동, Claude Code 연결은 최소 `1분`(`30초` 선택 시 `Claude Code 최소 1분` 안내), 429 제한 시 최소 1분 간격 고정 재시도(`retry-after: 0` 응답 포함) 및 수동 새로고침 보호)
- **데스크톱 알림**: Windows 알림 센터(WinRT 토스트)로 70%·85% 도달, 70% 이상 사용 한도 리셋 완료, `claude.ai` 세션 만료 1회성 알림 전송 (대시보드 상단 `알림` 버튼에서 항목별 설정 전환)
- **갱신 상태 표시**: 계정 카드 하단에 `● 12초 전 갱신 · 다음 확인 18초 후 · 30초 주기`를 1초 단위로 표시하고, 조회할 때마다 점이 깜빡여 값이 그대로여도 자동 갱신이 동작하는지 확인 가능 (백오프 중에는 재시도 시각, 계정 비활성·인증 만료 시 `자동 갱신 중지`). 플로팅 위젯(카드 헤더 배지·간단 바 툴팁)과 트레이 툴팁(계정별 `5h`·`7d` 요약 + `마지막 갱신 HH:MM`)에도 표시
- 사용률 %가 표시되는 시스템 트레이 아이콘·계정별 요약 툴팁·메뉴
- Windows 시작 시 자동 실행 선택 (대시보드는 열지 않고 트레이와 위젯만 표시)

### Android (8.0 이상 · Claude 전용)
- 계정 연결: `claude.ai` 웹 로그인(앱 내 WebView)으로 Personal · Work 등 여러 Claude 계정 독립 연결
- 상태 표시줄 실시간 % 아이콘 (단일 최고 사용률 모드, 재부팅·앱 업데이트 후 자동 복구) 및 확장 알림(`5h`/`7d` %, 리셋 일시, 마지막 갱신 시각, 즉시 새로고침)
- 자동 갱신 주기 선택 (기본 `3분`, `1분`/`3분`/`5분` 전환), 화면을 켜면 주기가 지난 값은 바로 갱신
- 대시보드 계정 카드에 `마지막 갱신 HH:MM` 표시
- 홈 화면 위젯: 2x1 간단 위젯, 4x2 상세 위젯
- 70% · 85% 도달 알림, 70% 이상 사용 한도의 리셋 완료 알림(`7d` 100% 시 `5h` 억제), 세션 만료 1회성 알림(`다시 로그인` 바로가기 액션)

## 저장소 구조

```text
SeeUseProject/
├── apps/
│   ├── windows/            # Tauri 2 + Rust + React 19 + TypeScript + Tailwind CSS
│   │   ├── src/            # 화면 (core: 공통 계산 로직, components, hooks, services, types)
│   │   └── src-tauri/      # Rust 백엔드 (alerts, auth, providers/{claude,gemini,antigravity}, tokens, vault, storage, tray, widget)
│   └── android/            # Kotlin + Jetpack Compose + Jetpack Glance (Claude 전용)
│       └── app/src/main/java/com/usagepulse/android/
│                           # core, data, auth, service, widget, notification, ui
├── .github/workflows/      # GitHub Actions: CI on every push, release-check (audits + release builds)
├── scripts/                # 버전 동기화 스크립트 (bump-version.ps1)
├── docs/                   # Phase별 작업계획서 및 인수인계 문서
├── shared/
│   ├── UI_DATA_SPEC.md     # 공통 데이터 모델과 표시 규칙 (초기화 시각, Pace, 70%/85%)
│   ├── PROVIDER_SPECS.md   # Claude · Gemini API 명세, 로컬 소스 규칙 및 백오프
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
.\gradlew.bat testDebugUnitTest  # 단위 테스트
.\gradlew.bat assembleRelease    # 릴리스 APK 만들기
```

- APK: `apps/android/app/build/outputs/apk/release/`
- release APK는 저장소에 넣지 않은 전용 키로 서명합니다. 사용자 홈의 `.android/usagepulse-release.properties`에 아래 값이 있으면 그 키를 쓰고, 없으면 서명하지 않은 `app-release-unsigned.apk`를 만듭니다(바로 설치할 수 없음).

  ```properties
  # storeFile은 이 파일과 같은 폴더를 기준으로 한 이름입니다.
  storeFile=usagepulse-release.jks
  storePassword=비밀번호
  keyAlias=usagepulse
  ```
- 같은 키로 서명한 APK만 기존 앱 위에 업데이트로 설치됩니다. 두 파일을 안전한 곳에 백업하고 저장소에는 올리지 마세요.
- macOS · Linux에서는 `./gradlew`를 씁니다.

빌드 결과물과 `releases/` 폴더는 저장소에 올리지 않습니다 (`.gitignore`).

## 보안과 개인정보
- 소스와 배포 바이너리에 Google OAuth 클라이언트 ID·비밀 값을 포함하지 않습니다.
- Claude 세션 쿠키·OAuth 토큰은 계정별로 OS 보안 저장소에 암호화해 두며, 로그나 화면에 출력하지 않습니다.
- Windows 앱은 조회 실패 같은 오류를 `%APPDATA%\com.usagepulse.desktop\diagnostics.log`에 기록합니다. 토큰·이메일·계정 ID는 가리고, 외부로 보내지 않습니다. 대시보드 아래쪽 `진단 로그 열기`로 볼 수 있습니다.
- Android 앱도 같은 방식으로 앱 전용 저장소에만 기록하며, 설정의 `진단 로그`에서 보고 복사할 수 있습니다.
- Windows Antigravity 연동은 로컬 `127.0.0.1` 에이전트의 읽기 전용 `GetUserStatus` · `RetrieveUserQuotaSummary` 2종 메서드만 허용 목록(allowlist)으로 호출하며(`ClaimBankedQuotaReset` 등 상태 변경 RPC 차단), CSRF 토큰은 조회 시점에만 일시적으로 읽고 저장·출력하지 않습니다.
- Windows Claude Code / Gemini CLI 연동은 `~/.claude/.credentials.json` · `~/.gemini/oauth_creds.json`을 읽기 전용으로만 읽으며, 토큰을 볼트에 복사하거나 앱에서 갱신하지 않습니다.
- **Windows 앱을 지울 때**: 제거 프로그램에서 앱 데이터 삭제(`Delete the application data`)를 선택하면 `%APPDATA%\com.usagepulse.desktop` 폴더와 자격 증명 관리자에 저장된 Claude 로그인이 함께 삭제됩니다. 선택하지 않으면 다시 설치할 때 쓸 수 있도록 둘 다 남습니다. 포터블 버전은 제거 프로그램이 없으므로, 파일을 지우기 전에 계정 관리에서 계정을 삭제하세요.

## 문제 해결
- **Windows에서 `네트워크 연결 실패`가 뜰 때**: 인터넷이 되는데도 계속 실패하면, 보안 프로그램(방화벽)이 UsagePulse의 연결을 허용할지 묻는 창(예: S1 VP의 `네트워크 연결 시도 탐지`)을 띄워 놓고 답을 기다리고 있을 수 있습니다. 답하기 전까지는 조회가 계속 시간 초과로 실패합니다.
  - 창에 적힌 프로그램 이름이 UsagePulse인지 확인하고 `허용`을 누르면 1~2분 안에 자동으로 다시 조회합니다. 창은 화면 오른쪽 아래에 뜨며 다른 창에 가려져 있을 수 있습니다.
  - 허용은 보통 프로그램마다 따로 기억되므로, 새 버전을 처음 실행하면 다시 물을 수 있습니다.
  - 창이 없거나 회사 정책으로 직접 허용할 수 없으면 보안 담당자에게 요청하세요. 필요한 연결은 `api.anthropic.com`, `claude.ai`, `cloudcode-pa.googleapis.com`의 TCP 443(HTTPS)입니다.
  - 로컬 Antigravity 조회는 PC 내부 통신(`127.0.0.1`)이라 방화벽의 영향을 받지 않습니다.
- **회사 프록시·인증서를 쓰는 PC**: Windows의 수동 프록시 설정과 인증서 저장소를 따릅니다. 프록시 설정을 바꾸면 UsagePulse를 다시 실행해야 적용되며, 자동 구성 스크립트(PAC)는 지원하지 않습니다.
- **Windows에서 Gemini 사용량이 멈춰 있을 때**: Antigravity 또는 Gemini CLI가 실행 중일 때만 새 값으로 갱신됩니다. 도구를 실행하면 다음 폴링 주기에 자동으로 업데이트됩니다.
- **Android에서 새 버전이 기존 앱 위에 설치되지 않을 때**: v0.2.15부터 서명 키가 바뀌었습니다. v0.2.14 이하를 쓰고 있었다면 기존 앱을 한 번 삭제한 뒤 설치하고 Claude 계정에 다시 로그인하세요. 다음 버전부터는 그대로 업데이트됩니다.
- **예전 `oauth_pkce` Gemini 계정이 남아 있을 때**: v0.2.0부터 브라우저 Google 로그인 방식은 지원하지 않습니다. 계정 관리에서 기존 계정을 삭제한 뒤 Antigravity 또는 Gemini CLI로 다시 연결해 주세요.

## 개발 방식
Claude Opus 5.5와 Gemini가 번갈아 이어서 개발하는 릴레이 방식으로 만들었습니다.
- 규칙과 아키텍처: [AGENTS.md](AGENTS.md)
- 작업 목록과 진행 상태: [TASKS.md](TASKS.md)
- 현재 인계 상태: [HANDOFF.md](HANDOFF.md)

작업 하나를 마칠 때마다 빌드·테스트를 통과시킨 뒤 커밋 하나로 남깁니다.
