#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

TARGET_INPUT=""
TARGET_URL=""
DRY_RUN=0
TMP_DIR=""
USE_TOKEN_AUTH=0
VERSION_TAG_REGEX='^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?([+][0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$'

usage() {
  cat <<'EOF'
Usage: scripts/sync-gitee.sh --repo <url> [--dry-run]

Mirror the local main branch and semantic-version tags to an explicit
Gitee repository without force-pushing.

Options:
  -r, --repo <url>  Explicit Gitee repository URL:
                    https://gitee.com/<owner>/<repo>[.git]
                    git@gitee.com:<owner>/<repo>[.git]
                    ssh://git@gitee.com/<owner>/<repo>[.git]
  -n, --dry-run     Check the remote and show the plan without pushing
  -h, --help        Show this help

Environment:
  GITEE_TOKEN       Optional Gitee token for HTTPS authentication
  GITEE_USERNAME    Username paired with GITEE_TOKEN (default: oauth2)

Only refs/heads/main and local tags matching vMAJOR.MINOR.PATCH are pushed.
The script never force-pushes, never pushes other branches, and never deletes
remote refs.
EOF
}

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

cleanup() {
  if [ -n "${TMP_DIR}" ] && [ -d "${TMP_DIR}" ]; then
    rm -rf "${TMP_DIR}"
  fi
}

trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

run_git() {
  if [ "${USE_TOKEN_AUTH}" -eq 1 ]; then
    LC_MESSAGES=C git -C "${REPO_ROOT}" -c credential.helper= "$@"
  else
    git -C "${REPO_ROOT}" "$@"
  fi
}

is_valid_segment() {
  local value="$1"
  case "${value}" in
    ''|.|..) return 1 ;;
    [!A-Za-z0-9]*) return 1 ;;
    *[!A-Za-z0-9._-]*) return 1 ;;
  esac
  return 0
}

parse_owner_repo() {
  local path="$1"
  local owner=""
  local repo=""

  case "${path}" in
    ''|/*|*/|*/*/*) return 1 ;;
  esac
  case "${path}" in
    */*) ;;
    *) return 1 ;;
  esac

  owner="${path%%/*}"
  repo="${path#*/}"
  case "${repo}" in
    *.git) repo="${repo%.git}" ;;
  esac

  is_valid_segment "${owner}" || return 1
  is_valid_segment "${repo}" || return 1
  printf '%s/%s\n' "${owner}" "${repo}"
}

normalize_gitee_url() {
  local raw="$1"
  local rest=""
  local normalized=""

  case "${raw}" in
    *[[:space:]]*|*'?'*|*'#'*|*$'\r'*|*$'\n'*) return 1 ;;
  esac

  case "${raw}" in
    https://gitee.com/*)
      rest="${raw#https://gitee.com/}"
      ;;
    git@gitee.com:*)
      rest="${raw#git@gitee.com:}"
      ;;
    ssh://git@gitee.com/*)
      rest="${raw#ssh://git@gitee.com/}"
      ;;
    *)
      return 1
      ;;
  esac

  case "${rest}" in
    */) rest="${rest%/}" ;;
  esac

  normalized="$(parse_owner_repo "${rest}")" || return 1

  case "${raw}" in
    https://*) printf 'https://gitee.com/%s.git\n' "${normalized}" ;;
    git@gitee.com:*) printf 'git@gitee.com:%s.git\n' "${normalized}" ;;
    *) printf 'ssh://git@gitee.com/%s.git\n' "${normalized}" ;;
  esac
}

short_sha() {
  printf '%.12s' "$1"
}

remote_ref_sha() {
  local wanted_ref="$1"
  local refs_file="$2"
  awk -v wanted="${wanted_ref}" '$2 == wanted { print $1; exit }' "${refs_file}"
}

prepare_token_auth() {
  local target="$1"
  local username=""
  local askpass=""

  if [ -z "${GITEE_TOKEN:-}" ]; then
    return 0
  fi

  case "${target}" in
    https://*) ;;
    *) return 0 ;;
  esac

  case "${GITEE_TOKEN}" in
    *$'\r'*|*$'\n'*) die "GITEE_TOKEN must be a single line." ;;
  esac

  username="${GITEE_USERNAME:-oauth2}"
  case "${username}" in
    ''|*$'\r'*|*$'\n'*) die "GITEE_USERNAME must be a non-empty single line." ;;
  esac

  askpass="${TMP_DIR}/git-askpass.sh"
  cat > "${askpass}" <<'ASKPASS'
#!/bin/sh
case "$1" in
  *Username*) printf '%s\n' "${GITEE_USERNAME:-oauth2}" ;;
  *Password*) printf '%s\n' "${GITEE_TOKEN:-}" ;;
  *) exit 1 ;;
esac
ASKPASS
  chmod 700 "${askpass}"

  export GITEE_TOKEN
  export GITEE_USERNAME="${username}"
  export GIT_ASKPASS="${askpass}"
  export GIT_TERMINAL_PROMPT=0
  USE_TOKEN_AUTH=1
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    -r|--repo)
      [ "$#" -ge 2 ] || die "Missing value for $1."
      [ -z "${TARGET_INPUT}" ] || die "The Gitee repository was specified more than once."
      TARGET_INPUT="$2"
      shift 2
      ;;
    --repo=*)
      [ -z "${TARGET_INPUT}" ] || die "The Gitee repository was specified more than once."
      TARGET_INPUT="${1#*=}"
      [ -n "${TARGET_INPUT}" ] || die "--repo requires a non-empty Gitee repository URL."
      shift
      ;;
    -n|--dry-run)
      DRY_RUN=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    --)
      shift
      [ "$#" -eq 0 ] || die "Unexpected positional argument. Pass the repository with --repo."
      ;;
    -*)
      die "Unknown option. Use --help for usage."
      ;;
    *)
      die "Unexpected positional argument. Pass the repository with --repo."
      ;;
  esac
done

[ -n "${TARGET_INPUT}" ] || {
  usage >&2
  die "An explicit Gitee repository is required with --repo."
}

TARGET_URL="$(normalize_gitee_url "${TARGET_INPUT}")" || die "Repository must be an explicit gitee.com URL without credentials, query parameters, or fragments."

command -v git >/dev/null 2>&1 || die "git is required."

inside_work_tree="$(run_git rev-parse --is-inside-work-tree 2>/dev/null || true)"
[ "${inside_work_tree}" = "true" ] || die "Script is not running inside a Git work tree: ${REPO_ROOT}"

shallow_state="$(run_git rev-parse --is-shallow-repository 2>/dev/null || printf 'unknown')"
if [ "${shallow_state}" = "true" ]; then
  die "Shallow repositories are not supported. Run 'git fetch --unshallow' first."
fi

if ! run_git show-ref --verify --quiet refs/heads/main; then
  die "Local branch 'main' does not exist."
fi
LOCAL_MAIN="$(run_git rev-parse --verify 'refs/heads/main^{commit}')"

LOCAL_TAGS=()
TAG_REFS="$(run_git for-each-ref --sort=refname --format='%(refname)' refs/tags)"
while IFS= read -r tag_ref; do
  [ -n "${tag_ref}" ] || continue
  tag="${tag_ref#refs/tags/}"
  if [[ "${tag}" =~ ${VERSION_TAG_REGEX} ]]; then
    if ! run_git rev-parse --verify --quiet "refs/tags/${tag}^{commit}" >/dev/null; then
      die "Version tag '${tag}' does not point to a commit."
    fi
    LOCAL_TAGS+=("${tag}")
  fi
done <<EOF
${TAG_REFS}
EOF

tmp_base="${TMPDIR:-/tmp}"
tmp_base="${tmp_base%/}"
[ -n "${tmp_base}" ] || tmp_base="/"
TMP_DIR="$(mktemp -d "${tmp_base}/soundmixer-gitee-sync.XXXXXX")" || die "Unable to create a temporary directory."
chmod 700 "${TMP_DIR}"

prepare_token_auth "${TARGET_URL}"

REMOTE_REFS_FILE="${TMP_DIR}/remote-refs"
if ! run_git ls-remote --heads --tags "${TARGET_URL}" > "${REMOTE_REFS_FILE}"; then
  die "Unable to read Gitee repository '${TARGET_URL}'. Check that it exists and authentication is valid."
fi

REMOTE_MAIN="$(remote_ref_sha refs/heads/main "${REMOTE_REFS_FILE}")"
MAIN_PUSH=0
MAIN_STATUS="up to date"

if [ -z "${REMOTE_MAIN}" ]; then
  MAIN_PUSH=1
  MAIN_STATUS="new branch"
elif [ "${REMOTE_MAIN}" = "${LOCAL_MAIN}" ]; then
  MAIN_STATUS="up to date"
else
  if ! run_git cat-file -e "${REMOTE_MAIN}^{commit}" 2>/dev/null; then
    die "Gitee main (${REMOTE_MAIN}) is not present locally. Fetch it before syncing."
  fi

  if run_git merge-base --is-ancestor "${REMOTE_MAIN}" "${LOCAL_MAIN}"; then
    MAIN_PUSH=1
    MAIN_STATUS="fast-forward"
  else
    ancestor_status=$?
    if [ "${ancestor_status}" -gt 1 ]; then
      die "Unable to compare local main with Gitee main."
    fi

    if run_git merge-base --is-ancestor "${LOCAL_MAIN}" "${REMOTE_MAIN}"; then
      die "Local main is behind Gitee main. Fetch and merge before syncing."
    else
      behind_status=$?
      if [ "${behind_status}" -gt 1 ]; then
        die "Unable to compare local main with Gitee main."
      fi
      die "Local main and Gitee main have diverged. Resolve the history before syncing."
    fi
  fi
fi

TAGS_TO_PUSH=()
if [ "${#LOCAL_TAGS[@]}" -gt 0 ]; then
  for tag in "${LOCAL_TAGS[@]}"; do
    local_tag_sha="$(run_git rev-parse --verify "refs/tags/${tag}")"
    remote_tag_sha="$(remote_ref_sha "refs/tags/${tag}" "${REMOTE_REFS_FILE}")"

    if [ -z "${remote_tag_sha}" ]; then
      TAGS_TO_PUSH+=("${tag}")
    elif [ "${remote_tag_sha}" = "${local_tag_sha}" ]; then
      :
    else
      die "Version tag '${tag}' conflicts with Gitee (local $(short_sha "${local_tag_sha}"), remote $(short_sha "${remote_tag_sha}")). Refusing to overwrite an existing tag."
    fi
  done
fi

tag_is_planned() {
  local candidate="$1"
  local item=""
  if [ "${#TAGS_TO_PUSH[@]}" -gt 0 ]; then
    for item in "${TAGS_TO_PUSH[@]}"; do
      if [ "${item}" = "${candidate}" ]; then
        return 0
      fi
    done
  fi
  return 1
}

printf 'Gitee repository: %s\n' "${TARGET_URL}"
printf 'Local main:       %s\n' "$(short_sha "${LOCAL_MAIN}")"
if [ -n "${REMOTE_MAIN}" ]; then
  printf 'Gitee main:       %s\n' "$(short_sha "${REMOTE_MAIN}")"
else
  printf 'Gitee main:       <missing>\n'
fi
printf '\nPlan:\n'
if [ "${MAIN_PUSH}" -eq 1 ]; then
  printf '  push  refs/heads/main (%s, %s)\n' "$(short_sha "${LOCAL_MAIN}")" "${MAIN_STATUS}"
else
  printf '  skip  refs/heads/main (up to date)\n'
fi

if [ "${#LOCAL_TAGS[@]}" -gt 0 ]; then
  for tag in "${LOCAL_TAGS[@]}"; do
    if tag_is_planned "${tag}"; then
      local_tag_sha="$(run_git rev-parse --verify "refs/tags/${tag}")"
      printf '  push  refs/tags/%s (%s)\n' "${tag}" "$(short_sha "${local_tag_sha}")"
    else
      printf '  skip  refs/tags/%s (up to date)\n' "${tag}"
    fi
  done
else
  printf '  skip  version tags (none found)\n'
fi

PUSH_REFS=()
if [ "${MAIN_PUSH}" -eq 1 ]; then
  PUSH_REFS+=("refs/heads/main:refs/heads/main")
fi
if [ "${#TAGS_TO_PUSH[@]}" -gt 0 ]; then
  for tag in "${TAGS_TO_PUSH[@]}"; do
    PUSH_REFS+=("refs/tags/${tag}:refs/tags/${tag}")
  done
fi

if [ "${#PUSH_REFS[@]}" -eq 0 ]; then
  printf '\nAlready up to date. Nothing to push.\n'
  exit 0
fi

if [ "${DRY_RUN}" -eq 1 ]; then
  printf '\nDry run complete. No refs were pushed.\n'
  exit 0
fi

printf '\nPushing %s ref(s) to Gitee...\n' "${#PUSH_REFS[@]}"
run_git -c push.recurseSubmodules=no push --porcelain --no-follow-tags "${TARGET_URL}" "${PUSH_REFS[@]}"
printf 'Gitee mirror sync complete.\n'
