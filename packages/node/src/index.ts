import native, {
  type Answer as NativeAnswer,
  type ConditionConfig,
  type FieldValue,
  type RouteConfig,
} from "../native.cjs";

/** "error" | "error.user" | "error.system" */
export type RouteName<R extends Route> = R extends {
  readonly name: infer N extends string;
  readonly routes: infer C extends readonly Route[];
}
  ? N | `${N}.${RouteName<C[number]>}`
  : R["name"];

export interface SortlineConfig<R extends readonly Route[], F extends string> {
  readonly routes: R;
  readonly fallback?: Fallback<F>;
  readonly threshold?: number;
  readonly synonyms?: readonly (readonly string[])[];
}

export interface Route {
  readonly name: string;
  /** Optional only with `routes`: then the children's examples decide. */
  readonly when?: Condition;
  readonly routes?: readonly Route[];
  readonly priority?: number;
  /** Confidence its intents need, instead of the router's threshold. */
  readonly threshold?: number;
  readonly handle?: Handler;
}

export interface Fallback<F extends string = string> {
  readonly name: F;
  readonly handle?: Handler;
}

export type Handler = (context: DispatchContext) => unknown;

export interface DispatchContext {
  readonly input: RouteInput & Readonly<Record<string, unknown>>;
  readonly decision: Decision;
}

export interface RouteInput {
  readonly text: string;
}

export interface Router<N extends string, F extends string = never> {
  route<I extends RouteInput>(input: string | I): Decision<N, F>;
  dispatch<I extends RouteInput>(input: string | I): Promise<Decision<N, F>>;
}

export type Decision<N extends string = string, F extends string = string> =
  | {
      readonly matched: true;
      readonly route: N;
      readonly confidence: number;
      readonly candidates: readonly Candidate<N>[];
    }
  | {
      readonly matched: false;
      /** Null without a fallback. A plain `Decision` can come from any router. */
      readonly route: [F] extends [never] ? null : string extends F ? string | null : F;
      readonly confidence: 0;
      readonly candidates: readonly Candidate<N>[];
    };

export interface Candidate<N extends string = string> {
  readonly route: N;
  readonly matched: boolean;
  readonly confidence: number;
  readonly evidence: readonly Evidence[];
}

export interface Evidence {
  readonly condition: string;
  readonly matched: boolean;
  readonly confidence: number;
  /** Deciding words. Empty for field checks. */
  readonly terms: readonly string[];
}

declare const conditionBrand: unique symbol;
export interface Condition {
  readonly [conditionBrand]: true;
}

export interface IntentOptions {
  readonly unlike?: readonly string[];
  readonly threshold?: number;
}

export type Scalar = string | number | boolean | Date;
export interface StringOptions {
  readonly caseSensitive?: boolean;
}

export interface Field {
  eq(value: Scalar, options?: StringOptions): Condition;
  ne(value: Scalar, options?: StringOptions): Condition;
  gt(value: number | Date): Condition;
  gte(value: number | Date): Condition;
  lt(value: number | Date): Condition;
  lte(value: number | Date): Condition;
  between(min: number, max: number): Condition;
  between(min: Date, max: Date): Condition;
  in(values: readonly Scalar[], options?: StringOptions): Condition;
  notIn(values: readonly Scalar[], options?: StringOptions): Condition;
  like(pattern: string, options?: StringOptions): Condition;
  contains(value: Scalar, options?: StringOptions): Condition;
  startsWith(value: string, options?: StringOptions): Condition;
  endsWith(value: string, options?: StringOptions): Condition;
  matches(pattern: RegExp): Condition;
  isNull(): Condition;
  isNotNull(): Condition;
}

export type Examples = string | readonly string[];

export interface QuestionOptions {
  /** Confidence a label needs. */
  readonly threshold?: number;
  /** What the question is about, such as "invoice". Then only what a message says about it counts. */
  readonly clues?: Examples;
  readonly synonyms?: readonly (readonly string[])[];
}

export interface Question<V> {
  classify(input: string | RouteInput): Answer<V>;
  /** Cuts a message about more than one thing where it goes on to another label. */
  split(input: string | RouteInput): Part<V>[];
}

export interface ExtractOptions {
  /** Confidence a value needs. */
  readonly threshold?: number;
  /** Messages without the value, such as "weather in Texas" when it is a city. */
  readonly unlike?: Examples;
  readonly synonyms?: readonly (readonly string[])[];
}

/** Takes a value out of a message. */
export interface Extractor<V> {
  classify(input: string | RouteInput): Extracted<V>;
}

export interface Extracted<V> {
  /** Undefined when the message does not have it. */
  readonly value: V | undefined;
  /** The value as written, such as "€1,250". */
  readonly text: string | undefined;
  /** How well the words around the value fit the examples, or 0 without a value. */
  readonly confidence: number;
}

export interface SubjectsOptions extends ExtractOptions {
  /** Phrases that look similar but mean something else, such as "{checkout} works again". */
  readonly unlike?: Examples;
}

/** Finds everything that a message says the same about. */
export interface Subjects {
  classify(input: string | RouteInput): FoundSubjects;
}

export interface FoundSubjects {
  /** In the order of the message. Empty when there are none. */
  readonly value: readonly Subject[];
}

export interface Subject {
  /** As written, such as "checkout". */
  readonly name: string;
  /** The part of the message that says it, such as "checkout failing". */
  readonly text: string;
  readonly confidence: number;
}

export type Questions = Readonly<
  Record<string, Question<unknown> | Extractor<unknown> | Subjects>
>;

export interface Classifier<Q extends Questions> {
  classify(input: string | RouteInput): {
    readonly [K in keyof Q]: ReturnType<Q[K]["classify"]>;
  };
}

export interface Answer<V> {
  readonly value: V;
  /** Score of the chosen label, or 0 without one. */
  readonly confidence: number;
  /** Every label, highest score first. */
  readonly scores: readonly Score[];
}

/** A stretch of a message, with its own answer. */
export interface Part<V> extends Answer<V> {
  readonly text: string;
}

export interface Score {
  /** For `noul`: "yes" or "no". */
  readonly label: string;
  readonly confidence: number;
  /** Deciding words. */
  readonly terms: readonly string[];
}

export class SortlineConfigError extends Error {
  override name = "SortlineConfigError";
}

/** What the engine reads, except that a regex still has to become a field. */
interface Node extends Omit<ConditionConfig, "conditions"> {
  readonly conditions?: Node[];
  readonly regex?: RegExp;
}

class NodeCondition implements Condition {
  declare readonly [conditionBrand]: true;
  readonly node: Node;

  constructor(node: Node) {
    this.node = node;
    Object.freeze(this);
  }
}

function combine(kind: "and" | "or" | "not", conditions: Condition[]): Condition {
  return new NodeCondition({
    kind,
    conditions: conditions.map((condition) => toNode(condition, `${kind}()`)),
  });
}

/** Matches when every condition matches. */
export function and(...conditions: [Condition, ...Condition[]]): Condition {
  return combine("and", conditions);
}

/** Matches when at least one condition matches. */
export function or(...conditions: [Condition, ...Condition[]]): Condition {
  return combine("or", conditions);
}

/** Matches when the condition does not. */
export function not(condition: Condition): Condition {
  return combine("not", [condition]);
}

export const intent = Object.freeze({
  /** Matches when the text expresses what the examples say. */
  like(
    examples: Examples,
    { unlike = [], threshold }: IntentOptions = {},
  ): Condition {
    return new NodeCondition({
      kind: "intent",
      examples: toPhrases(examples, "intent.like()"),
      unlike: toPhrases(unlike, "intent.like()"),
      threshold,
    });
  },
});

const isString = (value: unknown): value is string => typeof value === "string";
const isDate = (value: unknown): value is Date =>
  value instanceof Date && !Number.isNaN(value.getTime());
const isNumber = (value: unknown) => typeof value === "number" && !Number.isNaN(value);
const isOrdered = (value: unknown) => isNumber(value) || isDate(value);
const isScalar = (value: unknown) => isString(value) || typeof value === "boolean" || isOrdered(value);

/** Selects a field of the input by its path, such as `customer.plan`. */
export function field(path: string): Field {
  if (!isString(path) || path === "") {
    throw new SortlineConfigError("field() needs the name of a field.");
  }
  const rule = (
    kind: string,
    values: readonly unknown[],
    accepts: (value: unknown) => boolean,
    expected: string,
    options?: StringOptions,
  ): Condition => {
    if (!Array.isArray(values) || !values.every(accepts)) {
      throw new SortlineConfigError(`field(${JSON.stringify(path)}).${kind}() takes ${expected}.`);
    }
    const caseSensitive = options?.caseSensitive;
    return new NodeCondition({ kind, path, values: values.map(toNative), caseSensitive });
  };
  const scalar = "a string, number, boolean or valid date";
  const ordered = "a number or valid date";
  return Object.freeze<Field>({
    eq: (value, options) => rule("eq", [value], isScalar, scalar, options),
    ne: (value, options) => rule("ne", [value], isScalar, scalar, options),
    gt: (min) => rule("gt", [min], isOrdered, ordered),
    gte: (min) => rule("gte", [min], isOrdered, ordered),
    lt: (max) => rule("lt", [max], isOrdered, ordered),
    lte: (max) => rule("lte", [max], isOrdered, ordered),
    between: (min: number | Date, max: number | Date) =>
      rule(
        "between",
        [min, max],
        (value) => isOrdered(value) && typeof value === typeof min,
        "two numbers or two valid dates",
      ),
    in: (values, options) => rule("in", values, isScalar, `a list, each ${scalar}`, options),
    notIn: (values, options) => rule("notIn", values, isScalar, `a list, each ${scalar}`, options),
    like: (pattern, options) => rule("like", [pattern], isString, "a string", options),
    contains: (value, options) => rule("contains", [value], isScalar, scalar, options),
    startsWith: (start, options) => rule("startsWith", [start], isString, "a string", options),
    endsWith: (end, options) => rule("endsWith", [end], isString, "a string", options),
    isNull: () => rule("isNull", [], isScalar, "nothing"),
    isNotNull: () => rule("isNotNull", [], isScalar, "nothing"),
    matches(regex) {
      if (!(regex instanceof RegExp)) {
        throw new SortlineConfigError(`field(${JSON.stringify(path)}).matches() takes a RegExp.`);
      }
      return new NodeCondition({ kind: "matches", path, regex });
    },
  });
}

/** Learns the intents and checks the routes. Throws a `SortlineConfigError` if they are unusable. */
export function sortline<const R extends readonly Route[], const F extends string = never>(
  config: SortlineConfig<R, F>,
): Router<RouteName<R[number]>, F> {
  // The engine knows names as strings only. They are the ones in `config`.
  return new NativeRouter(config) as unknown as Router<RouteName<R[number]>, F>;
}

/** Asks which one of the labels fits a message. Learns from the examples of each label. */
export function choice<const L extends string>(
  labels: Readonly<Record<L, Examples>>,
  options?: QuestionOptions,
): Question<L | undefined> {
  // The engine knows labels as strings only. They are the ones in `labels`.
  return new NativeQuestion("choice()", labels, false, options, (label) => label as L | undefined);
}

/** Asks a yes or no question. Learns from examples of both answers. A message that says both is unclear. */
export function noul(
  examples: { readonly yes: Examples; readonly no: Examples },
  options?: QuestionOptions,
): Question<boolean | undefined> {
  const labels = { yes: examples?.yes, no: examples?.no };
  return new NativeQuestion("noul()", labels, true, options, (label) =>
    label === undefined ? undefined : label === "yes",
  );
}

/**
 * Takes values out of a message, by the words around them. An example has the value in braces,
 * such as "my order number is {A-1043}", or only has the words next to it, such as "order number".
 */
export const extract = Object.freeze({
  /** Takes a number, such as an amount. */
  number(examples: Examples, options?: ExtractOptions): Extractor<number> {
    return new NativeExtractor<number>("extract.number()", true, examples, options);
  },
  /** Takes text, such as a name or an id. The value of an example shows what it looks like. */
  text(examples: Examples, options?: ExtractOptions): Extractor<string> {
    return new NativeExtractor<string>("extract.text()", false, examples, options);
  },
  /**
   * Finds everything that a message says the same about, such as all that is broken. You do not
   * name the subjects: "{checkout} is failing" also finds "the site" in "the site is failing".
   */
  subjects(examples: Examples, options?: SubjectsOptions): Subjects {
    return new NativeSubjects(examples, options);
  },
});

/** Groups questions and values, to get them all from the same message. */
export function classifier<const Q extends Questions>(questions: Q): Classifier<Q> {
  const entries = Object.entries(questions ?? {});
  if (entries.length === 0) throw new SortlineConfigError("classifier() needs questions.");
  for (const [name, question] of entries) {
    if (typeof question?.classify !== "function") {
      throw new SortlineConfigError(
        `Question ${JSON.stringify(name)} must be a question, such as choice(), noul() or extract.text().`,
      );
    }
  }
  return Object.freeze({
    classify(message: string | RouteInput) {
      const input = toInput(message);
      const answers = entries.map(([name, question]) => [name, question.classify(input)]);
      return Object.fromEntries(answers) as ReturnType<Classifier<Q>["classify"]>;
    },
  });
}

class NativeQuestion<V> implements Question<V> {
  readonly #native;
  readonly #toValue: (label: string | undefined) => V;

  constructor(
    owner: string,
    labels: Readonly<Record<string, Examples>>,
    exclusive: boolean,
    { threshold, clues = [], synonyms }: QuestionOptions = {},
    toValue: (label: string | undefined) => V,
  ) {
    const config = {
      labels: Object.entries(labels ?? {}).map(([name, examples]) => ({
        name,
        examples: toPhrases(examples, `${owner} label ${JSON.stringify(name)}`),
      })),
      threshold,
      exclusive,
      clues: toPhrases(clues, `The clues of ${owner}`),
      synonyms: synonyms?.map((group) => [...group]),
    };
    this.#native = create(() => new native.NativeQuestion(config));
    this.#toValue = toValue;
  }

  classify(input: string | RouteInput): Answer<V> {
    return this.#answer(this.#native.classify(toInput(input).text));
  }

  split(input: string | RouteInput): Part<V>[] {
    const parts = this.#native.split(toInput(input).text);
    return parts.map(({ text, answer }) => ({ text, ...this.#answer(answer) }));
  }

  #answer({ label, confidence, scores }: NativeAnswer): Answer<V> {
    return { value: this.#toValue(label), confidence, scores };
  }
}

class NativeExtractor<V extends string | number> implements Extractor<V> {
  readonly #native;

  constructor(
    owner: string,
    number: boolean,
    examples: Examples,
    { threshold, unlike, synonyms }: ExtractOptions = {},
  ) {
    const config = {
      number,
      examples: toPhrases(examples, owner),
      threshold,
      unlike: unlike === undefined ? undefined : toPhrases(unlike, `${owner} unlike`),
      synonyms: synonyms?.map((group) => [...group]),
    };
    this.#native = create(() => new native.NativeExtractor(config));
  }

  classify(input: string | RouteInput): Extracted<V> {
    const found = this.#native.extract(toInput(input).text);
    if (!found) return { value: undefined, text: undefined, confidence: 0 };
    // The engine gives a number or a string. Which one is up to `number`.
    return { ...found, value: found.value as V };
  }
}

class NativeSubjects implements Subjects {
  readonly #native;

  constructor(
    examples: Examples,
    { unlike = [], threshold, synonyms }: SubjectsOptions = {},
  ) {
    const config = {
      examples: toPhrases(examples, "extract.subjects()"),
      unlike: toPhrases(unlike, "`unlike` of extract.subjects()"),
      threshold,
      synonyms: synonyms?.map((group) => [...group]),
    };
    this.#native = create(() => new native.NativeSubjects(config));
  }

  classify(input: string | RouteInput): FoundSubjects {
    return { value: this.#native.find(toInput(input).text) };
  }
}

/** Runs a constructor of the engine, which reports unusable configuration as an invalid argument. */
function create<T>(construct: () => T): T {
  try {
    return construct();
  } catch (error) {
    const unusable = error instanceof Error && "code" in error && error.code === "InvalidArg";
    throw unusable ? new SortlineConfigError(error.message) : error;
  }
}

function toPhrases(examples: Examples, owner: string): string[] {
  const phrases: readonly unknown[] = isString(examples) ? [examples] : examples;
  if (!Array.isArray(phrases) || !phrases.every(isString)) {
    throw new SortlineConfigError(`${owner} takes phrases as strings.`);
  }
  return [...phrases];
}

type Reader = (input: Input) => FieldValue;
type Input = DispatchContext["input"];

class NativeRouter implements Router<string, string> {
  readonly #native;
  /** One function per engine field, which reads its value from an input. */
  readonly #readers: Reader[];
  /** Route name to the handler of the route, or else of its closest parent. */
  readonly #handlers = new Map<string, Handler | undefined>();
  readonly #fallback: Handler | undefined;

  constructor({ routes, fallback, threshold, synonyms }: SortlineConfig<readonly Route[], string>) {
    if (!Array.isArray(routes)) throw new SortlineConfigError("`routes` must be a list.");
    assertHandler(fallback?.handle, "the fallback");
    this.#fallback = fallback?.handle;
    const readers = new Map<string, Reader>();
    const config = {
      routes: this.#compile(routes, "", undefined, readers),
      fallback: fallback?.name,
      threshold,
      synonyms: synonyms?.map((group) => [...group]),
      paths: [...readers.keys()],
    };
    this.#readers = [...readers.values()];
    this.#native = create(() => new native.NativeRouter(config));
  }

  #compile(
    routes: readonly Route[],
    parent: string,
    inherited: Handler | undefined,
    readers: Map<string, Reader>,
  ): RouteConfig[] {
    return routes.map(({ name, when, priority, threshold, routes: children, handle }) => {
      const path = parent + name;
      const node = when === undefined ? when : toNode(when, `Route ${JSON.stringify(path)}`);
      assertHandler(handle, `route ${JSON.stringify(path)}`);
      const handler = handle ?? inherited;
      this.#handlers.set(path, handler);
      return {
        name,
        when: node && resolve(node, readers),
        priority,
        threshold,
        routes: children && this.#compile(children, `${path}.`, handler, readers),
      };
    });
  }

  route(input: string | RouteInput): Decision {
    return this.#route(toInput(input));
  }

  #route(input: Input): Decision {
    return this.#native.route(
      input.text,
      this.#readers.map((read) => read(input)),
    ) as Decision;
  }

  async dispatch(message: string | RouteInput): Promise<Decision> {
    const input = toInput(message);
    const decision = this.#route(input);
    const handle = decision.matched ? this.#handlers.get(decision.route) : this.#fallback;
    await handle?.({ input, decision });
    return decision;
  }
}

/** Registers the fields a condition reads. A regex becomes a field of its own that is true or false. */
function resolve(
  { conditions, regex: pattern, ...node }: Node,
  readers: Map<string, Reader>,
): ConditionConfig {
  if (conditions) {
    return { ...node, conditions: conditions.map((child) => resolve(child, readers)) };
  }
  if (node.path === undefined) return node;
  const keys = node.path.split(".");
  const read = (input: Input) =>
    keys.reduce<unknown>((value, key) => (value as Record<string, unknown> | null)?.[key], input);
  if (!pattern) {
    readers.set(node.path, (input) => toNative(read(input)));
    return node;
  }
  // Without these flags, a regex remembers where its last match ended.
  const regex = new RegExp(pattern.source, pattern.flags.replace(/[gy]/g, ""));
  const path = `\0${node.path}\0${regex}`;
  readers.set(path, (input) => {
    const value = read(input);
    return isString(value) && regex.test(value);
  });
  const label = `field(${JSON.stringify(node.path)}).matches(${pattern})`;
  return { kind: "eq", path, values: [true], label };
}

function toNative(value: unknown): FieldValue {
  if (value === undefined || value === null) return null;
  if (isString(value) || typeof value === "number" || typeof value === "boolean") return value;
  if (value instanceof Date) return { date: value.getTime() };
  if (Array.isArray(value)) return { list: value.map(toNative) };
  return {};
}

function toInput(input: string | RouteInput): Input {
  const object = isString(input) ? { text: input } : input;
  if (!isString(object?.text)) throw new TypeError("The input needs a `text` string.");
  return object as Input;
}

function toNode(condition: unknown, owner: string): Node {
  if (condition instanceof NodeCondition) return condition.node;
  throw new SortlineConfigError(`${owner} needs a condition, such as intent.like() or field().eq().`);
}

function assertHandler(handle: unknown, owner: string): void {
  if (handle !== undefined && typeof handle !== "function") {
    throw new SortlineConfigError(`The handler of ${owner} must be a function.`);
  }
}
