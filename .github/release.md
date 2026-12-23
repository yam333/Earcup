**Earcup-Setup.exe** installs it for your account and doesn't need an administrator password. **Earcup.exe** is the same program without the installing: put it anywhere and run it.

Windows 10 or 11, 64-bit. The files aren't signed, so Windows may show a blue "Windows protected your PC" screen. *More info*, then *Run anyway*.

GitHub built both files from this tag. To check that:

```
gh attestation verify Earcup-Setup.exe --repo yam333/Earcup
```
