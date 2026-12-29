#!/usr/bin/env bash
# Inside the disposable Postgres container only.
set -euo pipefail
export AWS_ACCESS_KEY_ID=moot-test TEST_MOOT_AWS_REGION=us-east-1 TEST_MOOT_S3_BUCKET=moot-files
export TEST_MOOT_AZURE_STORAGE_ACCOUNT_NAME=mootstorage TEST_MOOT_AZURE_CONTAINER=moot-files
export TEST_MOOT_UPLOAD_INIT=1

# Create a private bucket and container. The application never provisions either.
put() {
  curl -fsS --retry 10 --retry-delay 1 --retry-connrefused --max-time 10 -X PUT -o /dev/null "$@"
}
put --aws-sigv4 aws:amz:us-east-1:s3 -u "$AWS_ACCESS_KEY_ID:$AWS_SECRET_ACCESS_KEY" \
  https://s3.us-east-1.amazonaws.com/moot-files
stamp=$(LC_ALL=C date -u '+%a, %d %b %Y %T GMT')
version=2023-11-03
hex=$(printf %s "$AZURE_STORAGE_ACCOUNT_KEY" | openssl base64 -d -A | od -An -tx1 | tr -d ' \n')
signature=$(
  printf PUT
  printf '\n%.0s' {1..12}
  printf 'x-ms-date:%s\nx-ms-version:%s\n/mootstorage/moot-files\nrestype:container' "$stamp" "$version"
)
mac=$(printf %s "$signature" | openssl dgst -sha256 -mac HMAC -macopt "hexkey:$hex" -binary | openssl base64 -A)
put -H "x-ms-date: $stamp" -H "x-ms-version: $version" -H "Authorization: SharedKey mootstorage:$mac" \
  'https://mootstorage.blob.core.windows.net/moot-files?restype=container'

one() {
  "$@" | tee /tmp/result
  grep -q '^test result: ok. 1 passed;' /tmp/result
}
one /cli --exact storage::sqlite_local
one /postgres /cli --ignored --exact storage::postgres_local
provider_cases() (
  local provider=$1
  if [[ $provider == s3 ]]; then
    unset TEST_MOOT_AZURE_CONTAINER TEST_MOOT_AZURE_STORAGE_ACCOUNT_NAME AZURE_STORAGE_ACCOUNT_KEY
  else
    unset TEST_MOOT_S3_BUCKET TEST_MOOT_AWS_REGION AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY
  fi
  export TEST_MOOT_UPLOADS=$provider
  for db in sqlite postgres attachment; do
    export TEST_MOOT_STORAGE_CASE=${db}_$provider TEST_MOOT_UPLOAD_PREFIX=moot-test-$db
    echo "Testing $TEST_MOOT_STORAGE_CASE"
    case $db in
      sqlite) one /cli --ignored --exact "storage::$TEST_MOOT_STORAGE_CASE" ;;
      postgres) one /postgres /cli --ignored --exact "storage::$TEST_MOOT_STORAGE_CASE" ;;
      attachment) one /it --ignored --exact files::private_attachment_on_a_remote_service ;;
    esac
  done
)
provider_cases s3
provider_cases azure

# The helper trades the disposable account key for short-lived container credentials before exec.
unset TEST_MOOT_S3_BUCKET TEST_MOOT_AWS_REGION AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY
export TEST_MOOT_UPLOADS=azure TEST_MOOT_STORAGE_CASE=sqlite_azure_sas TEST_MOOT_UPLOAD_PREFIX=moot-test-sas
echo "Testing $TEST_MOOT_STORAGE_CASE"
one python3 /azurite-sas.py /cli --ignored --exact "storage::$TEST_MOOT_STORAGE_CASE"
