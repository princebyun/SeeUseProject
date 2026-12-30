# Phase 7 작업계획서: 배포용 Gemini 사용량 소스 정리

> 작성 2026-12-07 · 작성 Claude Opus 5.5 · 상태: **사용자 검토 대기** (승인 후 `T7.1`부터 진행)
> 작업 목록: [TASKS.md](../TASKS.md) Phase 7 · 진행 상태: [HANDOFF.md](../HANDOFF.md) · 에이전트용 인수인계서(영문): [PHASE7_HANDOFF.md](PHASE7_HANDOFF.md)

## 1. 배경
- Phase 6에서 Gemini 로그인을 고치면서 Gemini CLI의 공개 OAuth 클라이언트 값(클라이언트 ID, `client_secret`)을 소스에 넣었습니다. 본인 사용에는 문제없지만 배포에는 맞지 않습니다.
  - 앱이 Gemini CLI로 가장해 로그인합니다. Google 동의 화면에 다른 앱 이름이 나오고, 정책 위반 소지가 있습니다. Google이 막으면 모든 사용자의 Gemini 기능이 함께 멈춥니다.
  - GitHub push protection이 이 값을 비밀 키로 감지해 push를 막았습니다(2026-12-07, 사용자가 허용 처리한 뒤 push).
  - Android에는 대안이 없습니다. 휴대폰에는 Gemini CLI도 Antigravity도 없습니다.
- 개발 PC 조사(2026-12-07) 결과는 이렇습니다.
  - 사용자는 Gemini를 **Antigravity IDE**로 쓰고, Gemini CLI 로그인은 없습니다.
  - Antigravity가 실행 중이면 PC 안의 에이전트 엔진에서 모델별 사용량을 **Google 로그인이나 비밀 값 없이** 읽을 수 있습니다(4.2절).

## 2. 결정 사항 (2026-12-07)
| # | 결정 |
|---|---|
| 1 | Android 앱에서 Gemini 사용량 기능을 뺀다 (Claude 전용). |
| 2 | Windows 앱은 Claude와 Gemini를 모두 보여 준다. |
| 3 | Windows의 Gemini 사용량은 **Antigravity 로컬 조회**와 **Gemini CLI 로그인 파일 읽기**로 가져온다. |
| 4 | Antigravity 안의 Claude 모델 한도는 보여 주지 않는다. |
| 5 | 1~3에 따라, 앱이 직접 하는 Google 로그인과 소스의 Gemini CLI 클라이언트 값을 없앤다. |

## 3. 목표와 범위
**목표**
- 소스와 배포 파일 어디에도 Google OAuth 클라이언트 비밀 값이 없게 한다.
- Windows에서 Antigravity 사용자도 Gemini 사용량(남은 %, 초기화 시각, Pace)을 본다.
- Gemini CLI 사용자는 CLI 로그인 파일로 계속 본다.
- Android는 Claude 기능만 남기되, 기존 설정과 Claude 계정 데이터가 깨지지 않게 한다.

**범위 밖**
- Antigravity 안의 Claude 등 Gemini가 아닌 모델의 한도 (결정 4)
- Android의 Gemini 기능
- Claude 쪽 기능 변경
- 이미 GitHub에 올라간 커밋 기록의 Gemini CLI 값 삭제 (6장 D1)

## 4. 설계

### 4.1 Android: Claude 전용
- **제거**
  - Gemini 로그인: `GeminiAppAuthManager`, `GoogleOAuthLoopback`, `GoogleTokenClient`
  - Gemini 조회: `GeminiQuotaClient`, 저장 형식 `GeminiPkceCredential`
  - 화면: 계정 추가 대화상자의 Gemini 버튼, 대시보드·위젯·상태 표시줄의 Gemini 표시
  - 관련 테스트 4개와 테스트 도우미, `androidx.browser` 의존성 (다른 사용처가 없을 때)
- **상태 표시줄**: "Claude + Gemini 듀얼" 모드를 빼고 단일(최고 사용률) 모드만 남긴다 (6장 D2).
- **기존 데이터 호환**
  - 설정에 저장된 듀얼 모드 값은 단일 모드로 읽는다. 모르는 값 때문에 설정 전체가 초기화되면 안 된다.
  - `ProviderType.GEMINI`, `AuthMethod.OAUTH_PKCE`는 코드에 남겨 둔다. 지우면 예전 계정 목록을 읽지 못해 Claude 계정까지 사라질 수 있다.
  - 앱 시작 시, 남아 있는 Gemini 계정·인증 정보·스냅샷을 한 번 정리한다.
- 공통 규칙(초기화 시각 표시, Pace, 70%/85%)과 공통 코어 코드는 그대로 둔다.

### 4.2 Windows: Gemini 사용량 소스

#### (A) Antigravity 로컬 조회 — 새로 만듦
아래는 조사로 확인한 동작입니다. 대상은 Antigravity IDE와 에이전트 엔진 `%USERPROFILE%\.gemini\bin\agy.exe`(서명됨)이고, 엔진 내부 버전(`lsVersion`)은 2.38.0입니다.

1. **접속 정보 파일**: `%USERPROFILE%\.gemini\antigravity\daemon\hub_<httpPort>.json`
   - 키: `pid`, `httpPort`, `httpsPort`, `lsVersion`, `csrfToken`
   - 엔진이 뜰 때마다 새 파일이 생기고 지워지지 않는다(개발 PC에 100개 이상). → `pid`가 실제로 실행 중인 `agy.exe`인 파일만 쓴다. 파일은 Antigravity 소유이므로 앱이 지우지 않는다.
2. **조회 요청** (읽기 전용):
   ```http
   POST https://127.0.0.1:<httpsPort>/exa.language_server_pb.LanguageServerService/GetUserStatus
   Content-Type: application/json
   Connect-Protocol-Version: 1
   X-Codeium-Csrf-Token: <csrfToken>

   {"metadata":{"ideName":"antigravity","extensionName":"antigravity","locale":"en"}}
   ```
   - 토큰이 없으면 `401 unauthenticated: missing CSRF token`이 온다.
   - 인증서가 자체 서명이다. `127.0.0.1` 전용 HTTP 클라이언트에서만 인증서 검사를 끈다. `httpPort`(HTTP)로도 같은 요청이 되는지 T7.3에서 확인하고, 되면 HTTP를 우선 쓴다.
3. **응답에서 쓰는 값** (`userStatus`)
   - 요금제: `userTier.description`(예: `Google AI Pro`), `planStatus.planInfo.planName`
   - 모델별 한도: `cascadeModelConfigData.clientModelConfigs[]`의 `label`, `quotaInfo.remainingFraction`, `quotaInfo.resetTime`
   - 여러 모델이 한도 묶음(pool)을 공유한다. 조사 때 Gemini 모델과 `Orchestrator` 항목이 한 묶음, Claude 모델이 다른 묶음이었다. → **묶음 단위로 표시**하고, Gemini 모델이 없는 묶음은 숨긴다(결정 4).
   - `groupedModels`, `clientModelSorts`는 아직 분석하지 않았다. 묶음 판별에 쓸 수 있는지 T7.3에서 확인한다.
   - `remainingFraction`이 빠지고 `resetTime`만 있으면 0% 남음(다 씀)으로 본다. `retrieveUserQuota`와 같은 규칙이며, T7.3에서 확인한다.
   - `name`, `email`, `profilePictureUrl`도 들어 있다. 다루는 규칙은 4.4절에 있다.
4. **동작 규칙**
   - 계정 관리 화면은 Antigravity가 감지되면 "Antigravity 사용량 연결" 버튼을 보여 준다. 누르면 계정 1개(`authMethod: antigravity_local`)가 생긴다. 저장하는 인증 정보는 없다.
   - Antigravity가 꺼져 있으면 마지막 값과 "Antigravity를 실행하면 갱신됩니다" 안내를 보여 준다. 인증 만료로 처리하지 않는다. 사용량은 Antigravity를 쓸 때만 바뀌므로 실제 값과 어긋나지 않는다.
   - Antigravity 로그인 계정이 바뀌면 표시 정보만 갱신하고 계정은 1개로 유지한다.
   - **한도 주기**(Pace Marker용)는 응답에 없다. 초기화 전후의 `resetTime`을 관찰해 확정하고(T7.3), 확정 전에는 Pace 표시를 생략한다.

#### (B) Gemini CLI 로그인 파일 — 읽기 전용으로 변경
- **지금**: 가져올 때 토큰을 Windows 자격 증명 관리자에 복사하고, 만료되면 앱이 Gemini CLI 비밀 값으로 갱신한다.
- **변경**
  - 조회할 때마다 `%USERPROFILE%\.gemini\oauth_creds.json`을 다시 읽는다.
  - 앱은 토큰을 복사하거나 갱신하지 않는다. Gemini CLI가 실행될 때 파일을 직접 갱신한다.
  - 토큰이 만료됐으면 마지막 값과 "Gemini CLI를 실행하면 갱신됩니다" 안내를 보여 준다.
  - 조회 API는 지금과 같다(`loadCodeAssist`, `retrieveUserQuota`).
  - 이미 가져온 CLI 계정은 업데이트 후 첫 조회 때 파일 읽기 방식으로 바꾸고, 자격 증명 관리자에 복사해 둔 토큰을 지운다.

#### (C) 제거
- 브라우저 Google 로그인: `run_gemini_loopback_pkce_login`, IPC 명령 `start_gemini_pkce_login`, 계정 관리 화면의 "Gemini 브라우저 OAuth PKCE 로그인" 버튼
- 클라이언트 값과 토큰 처리: `DEFAULT_GOOGLE_CLIENT_ID` / `DEFAULT_GOOGLE_CLIENT_SECRET`, 비밀 값 결정·토큰 요청 코드, 토큰 갱신 `refresh_google_access_token`, 환경 변수 `USAGEPULSE_GOOGLE_CLIENT_ID` / `USAGEPULSE_GOOGLE_CLIENT_SECRET`
- 기존 `oauth_pkce` Gemini 계정은 자동으로 지우지 않는다. 토큰이 만료되면 "더 이상 지원하지 않는 연결 방식입니다" 안내와 함께 삭제를 권한다(6장 D4).
- **완료 기준**: `git grep -n -E "GOCSPX-|apps\.googleusercontent\.com" -- apps shared` 결과에 실제 클라이언트 값이 없어야 한다.

### 4.3 명세·문서 변경 (T7.1)
- `shared/PROVIDER_SPECS.md`의 Gemini 절을 다시 쓴다.
  - 추가: Antigravity 로컬 조회 절(4.2 A), Gemini CLI 읽기 전용(4.2 B)
  - 삭제: Windows·Android Google 로그인 절, 클라이언트 비밀 값 절
- `shared/UI_DATA_SPEC.md`
  - Gemini는 Windows 전용임을 명시한다.
  - `AuthMethod`에 `antigravity_local`을 추가하고, `oauth_pkce`는 예전 데이터 읽기용으로만 남긴다.
  - 소스(Antigravity, Gemini CLI)가 꺼져 있을 때의 표시 규칙과, 주기를 모를 때 Pace를 생략하는 규칙을 넣는다.
- `AGENTS.md`: Android는 Claude 전용, Windows Gemini 소스, 디렉터리 구조에 `docs/` 추가
- `README.md`는 T7.6에서 고친다.

### 4.4 보안 규칙
- `csrfToken`은 조회할 때마다 파일에서 읽는다. 저장하거나 로그·화면에 출력하지 않는다.
- Antigravity 엔진에는 **`GetUserStatus`만** 호출한다. 이 토큰으로는 에이전트를 조작하는 요청도 가능하므로, 다른 메서드는 호출하지 않는다.
- 응답의 `name`, `email`, `profilePictureUrl`은 로그와 테스트 자료에 남기지 않는다. 테스트용 응답 샘플은 이 값들을 지운 뒤 저장한다. 이메일은 다른 계정과 마찬가지로 화면 표시용으로만 로컬에 저장한다.
- 인증서 검사를 끄는 설정은 `127.0.0.1` 고정 주소 전용 클라이언트에만 적용한다.

## 5. 작업 목록
**순서**: 명세 → Android → Windows 새 소스 → Windows 정리 → 마무리.
Windows는 새 소스(T7.3, T7.4)를 먼저 만든 뒤 예전 로그인(T7.5)을 지운다. 그래야 어느 커밋에서든 Gemini를 볼 방법이 남는다.

| 작업 | 내용 | 주요 파일 | 검증 | 규모 |
|---|---|---|---|---|
| **T7.1** | 명세·문서 갱신 (4.3) | `shared/PROVIDER_SPECS.md`, `shared/UI_DATA_SPEC.md`, `AGENTS.md` | 문서 검토 | 작음 |
| **T7.2** | Android Claude 전용 (4.1) | `auth/`, `data/`, `ui/dashboard/`, `service/`, `widget/`, `app/build.gradle.kts`, 테스트 | `.\gradlew.bat testDebugUnitTest compileDebugKotlin assembleDebug` | 중간 |
| **T7.3** | Windows Antigravity 조회 모듈 (4.2 A) | `src-tauri/src/providers/antigravity.rs`(신규), 테스트 샘플 | `cargo check`, `cargo test`, 실행 중인 Antigravity로 실제 조회 | 중간 |
| **T7.4** | Windows 계정·폴링·화면 연결 (4.2 A) | `lib.rs`, `providers/scheduler.rs`, `models.rs`, `tauriBridge.ts`, `AccountManagerModal.tsx`, `types/models.ts` | `cargo test`, `pnpm typecheck`, `pnpm test`, 앱 실행 확인 | 중간 |
| **T7.5** | Windows Google 로그인 제거 + Gemini CLI 읽기 전용 (4.2 B·C) | `auth.rs`, `providers/gemini.rs`, `lib.rs`, `AccountManagerModal.tsx`, `tauriBridge.ts` | `cargo test`, `pnpm typecheck`, `pnpm test`, 4.2 C 완료 기준 | 중간 |
| **T7.6** | 마무리: README, 버전 0.2.0, 전체 검증, 배포 파일 | `README.md`, 버전 파일 4개, `releases/` | 두 앱 전체 테스트와 빌드 | 작음 |

**작업별 완료 조건**
- **T7.1**: 세 문서가 2장 결정과 4장 설계를 반영하고, Android Gemini 로그인과 클라이언트 비밀 값 관련 서술이 남아 있지 않다.
- **T7.2**
  - Android 소스에 Gemini 로그인·조회 코드와 화면이 없다.
  - 예전 데이터 호환 테스트를 통과한다: 듀얼 모드 설정은 단일 모드로 읽히고, Gemini 계정이 섞인 계정 목록에서 Claude 계정이 유지되며 Gemini 계정은 정리된다.
- **T7.3**
  - 실행 중인 엔진만 고른다(오래된 접속 파일은 무시).
  - 응답 샘플로 Gemini 묶음만 추출하고, 빠진 `remainingFraction`을 처리한다.
  - 토큰이 출력되지 않음을 테스트로 확인한다.
  - 실제 Antigravity에서 값을 읽는다.
  - 한도 주기 관찰 결과를 HANDOFF.md에 기록한다.
- **T7.4**
  - 계정 관리 화면에서 Antigravity를 연결하면 대시보드·플로팅 위젯·트레이에 Gemini 사용량이 나온다.
  - Antigravity를 끄면 마지막 값과 안내가 나온다.
- **T7.5**
  - Google 로그인 버튼과 명령, 클라이언트 값이 없다(4.2 C 완료 기준).
  - Gemini CLI 계정은 파일을 다시 읽어 조회하고, 토큰을 복사·갱신하지 않는다.
- **T7.6**
  - README에 바뀐 기능과 연결 방법을 반영한다.
  - 버전 0.2.0(Android `versionCode` 2)으로 두 앱 전체 테스트와 빌드를 통과한다.
  - `releases/`에 v0.2.0 파일을 만든다.

## 6. 결정이 필요한 항목 (기본값으로 진행, 바꾸려면 알려 주세요)
| # | 항목 | 기본값 | 대안 |
|---|---|---|---|
| D1 | GitHub 커밋 기록에 남은 Gemini CLI 값 | 그대로 둔다. Google이 이미 공개한 값이고 GitHub 허용 처리도 했다. | 기록을 다시 써서 강제 push한다. 커밋 번호가 바뀌므로 사용자 승인이 필요하다. |
| D2 | Android 상태 표시줄 듀얼 모드 | 제거하고 단일 모드로 전환 | Claude 5시간·7일 두 아이콘 모드로 바꿔 유지 |
| D3 | 버전 | 0.2.0 (Android에서 Gemini가 빠지는 큰 변경) | 0.1.1 |
| D4 | 예전 Windows `oauth_pkce` Gemini 계정 | 자동 삭제하지 않고 안내 후 사용자가 삭제 | 업데이트 시 자동 삭제 |

## 7. 위험과 대응
| 위험 | 대응 |
|---|---|
| Antigravity 내부 방식은 공개 문서가 없어 업데이트로 바뀔 수 있다 | 응답을 방어적으로 해석한다. 실패하면 "지원하지 않는 Antigravity 버전(`lsVersion`)" 안내와 마지막 값을 보여 준다. |
| `csrfToken`에 에이전트 조작 권한이 있다 | `GetUserStatus`만 호출하고 토큰은 저장·출력하지 않는다(4.4절). |
| Antigravity나 Gemini CLI가 꺼져 있으면 값이 멈춘다 | 마지막 값, 초기화 시각, 안내를 보여 준다. 사용량은 그 도구를 쓸 때만 바뀐다. |
| 한도 주기를 아직 모른다 | 관찰로 확정하기 전에는 Pace 표시를 생략한다. |
| 회사 방화벽(`S1 VP`) | Antigravity 조회는 PC 내부 통신이라 영향이 없다. Gemini CLI·Claude 조회는 프로그램을 처음 실행할 때 보안 프로그램 창에서 허용해야 한다(2026-12-30 정정). |
| Google·Anthropic이 제3자 도구의 내부 API 사용을 제한할 수 있다 | README에 명시한다. 실패해도 앱이 멈추지 않고 안내를 보여 준다. |

## 8. 진행 방식
- 기존 릴레이 규칙대로 작업 하나씩 진행한다: `[~]` → 구현 → 검증 → `[x]` → 커밋 → `git push origin main`.
- 작업을 마칠 때마다 HANDOFF.md에 결과와 다음 명령을 적는다.
- 6장의 기본값을 바꾸려면 해당 작업을 시작하기 전에 알려 주면 된다.
