### Install or update

```powershell
irm https://raw.githubusercontent.com/therajpoots/bolo/main/install.ps1 | iex
```

or as a Windows package (MSIX), which asks an administrator once to trust Bolo's certificate:

```powershell
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/therajpoots/bolo/main/install.ps1))) -Msix
```

By hand: open `Bolo.cer`, *Install Certificate*, *Local Machine*, *Place all certificates in the following store*, *Trusted People*. Then open `bolo-windows-x64.msix`. [More about it](https://github.com/therajpoots/bolo#as-a-windows-package-msix)
