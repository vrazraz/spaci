# Code-signing the Spaci Windows build

Unsigned `.exe` files trigger Microsoft SmartScreen warnings on first launch
("Windows protected your PC"). Signing with an Authenticode-compatible
certificate removes this barrier once the cert accumulates enough reputation
(or immediately for EV certificates).

## Prerequisites

- A code-signing certificate in `.pfx` format.
  - **OV certificate** — $70–200/year (Sectigo, Certum, GoGetSSL, etc.). Users
    still see SmartScreen on the first few launches until reputation accrues.
  - **EV certificate** — $300–500/year (requires a hardware token or cloud
    signing service such as Azure Trusted Signing). SmartScreen-clean from day 1.
- The Windows SDK (`signtool.exe` ships with it).

## One-time signing

```powershell
signtool sign `
  /f C:\path\to\spaci-signing.pfx `
  /p <password-or-use-/csp-if-token> `
  /fd sha256 `
  /tr http://timestamp.sectigo.com `
  /td sha256 `
  /d "Spaci — disk space visualizer" `
  /du https://github.com/razrazmv/Spaci `
  target\release\spaci.exe
```

Verify:

```powershell
signtool verify /pa /v target\release\spaci.exe
```

## Automated signing in CI

On GitHub Actions, store the cert as an encrypted base64 secret
(`WINDOWS_CERT_BASE64`) and the password as `WINDOWS_CERT_PASSWORD`. In the
release workflow:

```yaml
- name: Sign Windows binary
  run: |
    $cert = [System.Convert]::FromBase64String("${{ secrets.WINDOWS_CERT_BASE64 }}")
    [IO.File]::WriteAllBytes("cert.pfx", $cert)
    & "$env:WINDOWS_KITS\App Certification Kit\signtool.exe" sign `
      /f cert.pfx `
      /p "${{ secrets.WINDOWS_CERT_PASSWORD }}" `
      /fd sha256 `
      /tr http://timestamp.sectigo.com `
      /td sha256 `
      target/release/spaci.exe
    Remove-Item cert.pfx
```

## Azure Trusted Signing (recommended for EV without a hardware token)

Azure Trusted Signing gives EV-tier signing without a physical token and costs
about $10/month. Setup guide: <https://learn.microsoft.com/azure/trusted-signing/>.

```powershell
signtool sign `
  /v /debug /fd SHA256 `
  /tr "http://timestamp.acs.microsoft.com" /td SHA256 `
  /dlib "C:\Program Files\TrustedSigning\Azure.CodeSigning.Dlib.dll" `
  /dmdf "signing-metadata.json" `
  target\release\spaci.exe
```

## Don't strip the PDB before signing

Timestamping only works if the file hasn't been altered after signing. The
`strip = true` profile setting in `Cargo.toml` removes debug info *during*
compilation, before signing, so it's safe. Never run `strip` on an already-signed
binary.
