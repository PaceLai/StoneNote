# StoneNote 的 Hayro 中文 CID 回退补丁

来源为 crates.io 发布的 [hayro-interpret 0.10.0](https://crates.io/crates/hayro-interpret/0.10.0) 和 [hayro-font 0.6.0](https://crates.io/crates/hayro-font/0.6.0)，上游提交 `3edadef18b22fa36c9e836306beac99282fa1ff7`。两份源码各自保留 MIT 与 Apache-2.0 许可和上游说明，解释器包含原 ICC 文件及其许可。StoneNote 的修改如下。

- [cid.rs](hayro-font-0.6.0/src/cid.rs) 在 Type0 字体没有可用嵌入字形程序时，针对 Adobe-GB1 和 Adobe-CNS1 保留 `StandardMatch::Family` 的回退请求。这个版本只有 Arial 别名会走该分支。否则标准字体查询会与英文 Helvetica 共用解析结果，应用也无法得知原字符集。
- 根工作区通过 `[patch.crates-io]` 指向本地解释器。解释器源码未修改，其清单改用同目录下的字体解析器，移除未收录的示例入口。字体解析器更名为 `stonenote-hayro-font`，在 [standard_font.rs](hayro-font-0.6.0/src/standard_font.rs) 按原枚举调用官方 `hayro-font =0.6.0` 的 `get_font_data()`。因此依赖树同时出现两个包。这样能继续使用同一版本的 14 种标准替代字体，仓库内无需存放字体文件。两个本地包均禁止发布。
- 本机字库发现、字重和语言候选规则仍在 [stonenote-media](../../crates/media/src/fonts.rs)。独立的 `media-bench` 工作区使用未打补丁的官方依赖，保留原始实验对照。

升级时先检查上游的字符集判断和别名分类。移除根工作区补丁后运行 [混排测试](../../crates/media/tests/support/fonts.rs) 和本机样本测试。上游通过后可移除本目录、工作区排除项和 Android 的对应构建输入，更新根锁文件。

~~~powershell
cargo test --locked --release -p stonenote-media --test decode
cargo test --locked --release -p stonenote-media --test decode local_pdf_samples -- --ignored --nocapture
~~~
