#Requires -Version 7.4
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Join-Path $PSScriptRoot '..')

$repo = 'nulijiazaizhong/pictrelmesh'
$image = 'nulijiazaizhong/pictrelmesh-server'
$main = git ls-remote --exit-code origin refs/heads/main
if (($main -split '\s+')[0] -ne (git rev-parse HEAD) -or (git status --porcelain)) {
    throw 'Publish from a clean checkout of origin/main.'
}
$version = (Select-String server/Cargo.toml -Pattern '^version = "(\d+\.\d+\.\d+)"$').Matches.Groups[1].Value
if (!$version) { throw 'Missing server version' }
$tag = "server-v$version"
$release = "https://github.com/$repo/releases/tag/$tag"
$remoteTag = git ls-remote origin "refs/tags/$tag"
if (!$remoteTag) { throw "Wait for the [release]bump $version workflow to publish $tag first." }
$commit = ($remoteTag -split '\s+')[0]
git merge-base --is-ancestor $commit HEAD
if ((git show -s --format=%s $commit) -cne "[release]bump $version" -or
    !(git show "${commit}:server/Cargo.toml" | Select-String -SimpleMatch "version = `"$version`"" -Quiet)) {
    throw "$tag does not match the server release commit."
}

git archive --format=tar $commit | docker build --platform linux/amd64 --load -f deploy/Dockerfile `
    --label "org.opencontainers.image.revision=$commit" --label "org.opencontainers.image.version=$version" `
    --label "org.opencontainers.image.source=$release" -t "${image}:$version" -
$container = docker run -d --rm -p 127.0.0.1::21116 "${image}:$version"
try {
    $address = docker port $container 21116/tcp
    $page = Invoke-WebRequest "http://$address/" -TimeoutSec 10 -MaximumRetryCount 3 -RetryIntervalSec 1
    if (!$page.Content.Contains("href=`"$release`"")) { throw 'Server source link mismatch' }
} finally {
    docker stop $container
}

for ($i = 0; $i -lt 24; $i++) {
    $response = Invoke-WebRequest "https://api.github.com/repos/$repo/releases/tags/${tag}?check=$i" -SkipHttpErrorCheck -TimeoutSec 15
    if ($response.StatusCode -eq 200 -and ($response.Content | ConvertFrom-Json).html_url -eq $release) { break }
    if ($response.StatusCode -ne 404) { throw "GitHub returned HTTP $($response.StatusCode)" }
    Start-Sleep -Seconds 5
}
if ($i -eq 24) { throw "Check GitHub Actions for $tag and retry once the release is public." }
if ((git ls-remote --exit-code origin refs/heads/main) -ne $main) { throw 'origin/main changed during the build' }
docker tag "${image}:$version" "${image}:latest"
docker push "${image}:latest"
