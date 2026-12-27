Before the code:

```rust
/// Adds two numbers.
fn add(a: u32, b: u32) -> u32 {
	a + b // tabs too
}
```

```diff title="src/main.ts"
@@ -3,3 +3,4 @@ function main() {
 const a = 1;
-const b = 2;
+const b = 3;
+const c = "a line long enough that it has to wrap in the frame it stands in, as the answer does";
```

> A quote with **strong words**.
>
> Its second paragraph, long enough to be on more than one line of the answer, which it now is.

> [!WARNING]
> Something to be careful about, with `code`.

| Name | Value | Notes |
| :--- | ---: | :---: |
| alpha | 1 | short |
| beta | 20,000 | a longer note that takes the room which is left in this table and goes on |
| `gamma` | 3 | **strong** |

---

Area $\pi r^2$ and $x_{i+1} = \frac{a}{b}$ stand in a line.

$$
\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}
$$

<details>
<summary>Build log</summary>

hidden

</details>

<details open>
<summary>Open section</summary>

The text **inside** it.

- one
- two

</details>
