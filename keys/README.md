# keys/（本地密钥，勿提交）

```powershell
openidea-plugin keygen acme.key
```

- 发布者 id 与插件 id 前缀一致（`acme` → 只能签 `acme.*`）
- `*.key` 已在仓库 `.gitignore` 中忽略
- 打包示例见 `docs/05-打包发布.md`
