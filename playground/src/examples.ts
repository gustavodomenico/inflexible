// The sources live in ../examples so the playground and the SPEC share a single copy.
import fib from "../../examples/fib.ifx?raw";
import fizzBuzz from "../../examples/fizzBuzz.ifx?raw";
import main from "../../examples/main.ifx?raw";
import shape from "../../examples/shape.ifx?raw";
import shapes from "../../examples/shapes.ifx?raw";
import user from "../../examples/user.ifx?raw";
import userTest from "../../examples/tests/userTest.ifx?raw";

export interface SourceFile {
  readonly name: string;
  readonly content: string;
}

export interface Example {
  readonly id: string;
  readonly title: string;
  /** HTML shown in the problem panel. Static, trusted content. */
  readonly description: string;
  readonly entry: string;
  readonly files: readonly SourceFile[];
}

export const EXAMPLES: readonly Example[] = [
  {
    id: "fib",
    title: "Fibonacci",
    description: `
      <p>Print the 10th number of the Fibonacci sequence.</p>
      <h2>What to notice</h2>
      <ul>
        <li>No loops: repetition is a tail-recursive call (<code>fibStep</code>), which uses no stack.</li>
        <li><code>match</code> on an <code>Int</code>, with <code>_</code> for "any other value".</li>
        <li>A function that takes a value first is called on it: <code>fib(10).toString()</code>.</li>
        <li>Other functions of other modules take a prefix: <code>io::print</code>.</li>
      </ul>
      <h2>Expected output</h2>
      <pre>55</pre>`,
    entry: "fib.ifx",
    files: [{ name: "fib.ifx", content: fib }],
  },
  {
    id: "fizzBuzz",
    title: "FizzBuzz",
    description: `
      <p>For the numbers 1 to 15, print <code>Fizz</code> for multiples of 3,
      <code>Buzz</code> for multiples of 5, <code>FizzBuzz</code> for multiples of both,
      and the number itself otherwise.</p>
      <h2>What to notice</h2>
      <ul>
        <li><code>match</code> with multiple subjects instead of nested <code>if</code>s.</li>
        <li><code>list::range(1, 16)</code> has an exclusive end.</li>
        <li>The function is passed directly to <code>each</code>, with no lambda.</li>
      </ul>
      <h2>Expected output</h2>
      <pre>1\n2\nFizz\n4\nBuzz\nFizz\n7\n8\nFizz\nBuzz\n11\nFizz\n13\n14\nFizzBuzz</pre>`,
    entry: "fizzBuzz.ifx",
    files: [{ name: "fizzBuzz.ifx", content: fizzBuzz }],
  },
  {
    id: "user",
    title: "Users: Option and errors",
    description: `
      <p>Read users in the format <code>name;age;email</code> (email is optional), validate
      them, and print each user's contact or the error found.</p>
      <h2>What to notice</h2>
      <ul>
        <li><code>email: Option(String)</code>: there is no <code>null</code>.</li>
        <li><code>?</code> propagates errors; <code>toResult</code> and <code>mapError</code> add context.</li>
        <li><code>u.contact()</code> calls <code>contact</code> of <code>user.ifx</code>, the module of <code>u</code>'s type. Functions without a receiver take the prefix: <code>user::fromString</code>.</li>
        <li><code>User</code> values can only be constructed inside <code>user.ifx</code>.</li>
      </ul>
      <h2>Expected output</h2>
      <pre>ana@email.com\nBia has no email\nerror: invalid age: ...\nerror: empty name</pre>`,
    entry: "main.ifx",
    files: [
      { name: "main.ifx", content: main },
      { name: "user.ifx", content: user },
      { name: "tests/userTest.ifx", content: userTest },
    ],
  },
  {
    id: "shapes",
    title: "Shapes: sum types",
    description: `
      <p>Compute the total area of a list of shapes and print the name of each one.</p>
      <h2>What to notice</h2>
      <ul>
        <li>A sum type with two constructors, each with named fields.</li>
        <li>Inside the module, <code>Circle(radius: r)</code>; outside, <code>shape::Circle(radius: _)</code>.</li>
        <li><code>fold</code> to accumulate, with an explicit initial value; <code>s.area()</code> calls the function of <code>shape.ifx</code>.</li>
      </ul>
      <h2>Expected output</h2>
      <pre>circle\nrectangle\ntotal area: 9.141592653589793</pre>`,
    entry: "shapes.ifx",
    files: [
      { name: "shapes.ifx", content: shapes },
      { name: "shape.ifx", content: shape },
    ],
  },
];
