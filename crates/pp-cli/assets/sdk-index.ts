import {
  IR_VERSION,
  type ActionIr,
  type AgentName,
  type AskFallback,
  type ContextToken,
  type CriterionIr,
  type ExitCodeExpectationIr,
  type OnErrorPolicy,
  type PathMatcherIr,
  type PolicyIr,
  type RuleIr,
  type ShellTemplate,
  type StopConfigIr,
  type TextMatcherIr,
  type ToolRefIr,
} from './types.ts';

export type {
  ActionIr,
  AgentName,
  AskFallback,
  ContextToken,
  CriterionIr,
  ExitCodeExpectationIr,
  OnErrorPolicy,
  PathMatcherIr,
  PolicyIr,
  RuleIr,
  ShellTemplate,
  StopConfigIr,
  TextMatcherIr,
  ToolRefIr,
};

export const Context = {
  FilePath: '${{pp:file_path}}' as ContextToken,
  LastExecOutput: '${{pp:last_exec_output}}' as ContextToken,
  Command: '${{pp:command}}' as ContextToken,
  ToolName: '${{pp:tool_name}}' as ContextToken,
  Agent: '${{pp:agent}}' as ContextToken,
  Cwd: '${{pp:cwd}}' as ContextToken,
  SessionId: '${{pp:session_id}}' as ContextToken,
  GitBranch: '${{pp:git_branch}}' as ContextToken,
  Prompt: '${{pp:prompt}}' as ContextToken,
} as const;

export const Tools = {
  Shell: { kind: 'shell' } as ToolRefIr,
  FileRead: { kind: 'fileRead' } as ToolRefIr,
  FileWrite: { kind: 'fileWrite' } as ToolRefIr,
  FileEdit: { kind: 'fileEdit' } as ToolRefIr,
  Any: { kind: 'any' } as ToolRefIr,
  Mcp(server: string, tool?: string): ToolRefIr {
    return tool === undefined
      ? { kind: 'mcp', server }
      : { kind: 'mcp', server, tool };
  },
  Raw(name: string): ToolRefIr {
    return { kind: 'raw', name };
  },
} as const;

function toTextMatcher(input: RegExp | string): TextMatcherIr {
  if (input instanceof RegExp) {
    return { kind: 'regex', pattern: input.source, flags: input.flags };
  }
  return { kind: 'literal', value: input };
}

function toPathMatcher(input: string | string[] | RegExp): PathMatcherIr {
  if (input instanceof RegExp) {
    return { kind: 'regex', pattern: input.source, flags: input.flags };
  }
  return {
    kind: 'globs',
    patterns: Array.isArray(input) ? input : [input],
  };
}

function toArgv(cmd: ShellTemplate | string[]): string[] {
  return Array.isArray(cmd) ? [...cmd] : [...cmd.argv];
}

/**
 * Argv-safe tagged template for shell commands.
 * Splits static segments into tokens (respecting single/double quotes) and keeps
 * interpolated values (such as `Context.FilePath`) as discrete argv tokens so
 * the Rust runtime executes without shell injection.
 */
export function sh(
  strings: TemplateStringsArray,
  ...values: Array<string | number | ContextToken>
): ShellTemplate {
  const argv: string[] = [];
  let current = '';
  let hasCurrent = false;
  let quote: '"' | "'" | null = null;

  const pushStatic = (chunk: string) => {
    for (let i = 0; i < chunk.length; i++) {
      const ch = chunk[i];
      if (quote) {
        if (ch === quote) {
          quote = null;
        } else {
          current += ch;
          hasCurrent = true;
        }
      } else if (ch === '"' || ch === "'") {
        quote = ch;
        hasCurrent = true;
      } else if (/\s/.test(ch)) {
        if (hasCurrent) {
          argv.push(current);
          current = '';
          hasCurrent = false;
        }
      } else {
        current += ch;
        hasCurrent = true;
      }
    }
  };

  for (let i = 0; i < strings.length; i++) {
    pushStatic(strings[i]);
    if (i < values.length) {
      current += String(values[i]);
      hasCurrent = true;
    }
  }

  if (hasCurrent) {
    argv.push(current);
  }

  return { __ppShellTemplate: true, argv };
}

export function Always(): CriterionIr {
  return { type: 'always' };
}

export function and(...criteria: CriterionIr[]): CriterionIr {
  return { type: 'and', criteria };
}

export function or(...criteria: CriterionIr[]): CriterionIr {
  return { type: 'or', criteria };
}

export function not(criterion: CriterionIr): CriterionIr {
  return { type: 'not', criterion };
}

export interface IfToolInput {
  tool: ToolRefIr | ToolRefIr[];
  command?: RegExp | string;
  path?: string | string[] | RegExp;
  content?: RegExp | string;
}

export function IfTool(input: IfToolInput): CriterionIr {
  const out: CriterionIr = {
    type: 'ifTool',
    tools: Array.isArray(input.tool) ? input.tool : [input.tool],
  };
  if (input.command !== undefined) {
    out.command = toTextMatcher(input.command);
  }
  if (input.path !== undefined) {
    out.path = toPathMatcher(input.path);
  }
  if (input.content !== undefined) {
    out.content = toTextMatcher(input.content);
  }
  return out;
}

export function IfGitBranch(matcher: RegExp | string): CriterionIr {
  return {
    type: 'ifGitBranch',
    matcher: toTextMatcher(matcher),
  };
}

export interface IfGitDiffInput {
  files?: string | string[] | RegExp;
  addedLines?: RegExp | string;
  removedLines?: RegExp | string;
  hasChanges?: boolean;
}

export function IfGitDiff(input: IfGitDiffInput): CriterionIr {
  const out: CriterionIr = { type: 'ifGitDiff' };
  if (input.files !== undefined) {
    out.files = toPathMatcher(input.files);
  }
  if (input.addedLines !== undefined) {
    out.addedLines = toTextMatcher(input.addedLines);
  }
  if (input.removedLines !== undefined) {
    out.removedLines = toTextMatcher(input.removedLines);
  }
  if (input.hasChanges !== undefined) {
    out.hasChanges = input.hasChanges;
  }
  return out;
}

export function IfAgent(agent: AgentName | AgentName[]): CriterionIr {
  return {
    type: 'ifAgent',
    agents: Array.isArray(agent) ? agent : [agent],
  };
}

export function IfPrompt(matcher: RegExp | string): CriterionIr {
  return {
    type: 'ifPrompt',
    matcher: toTextMatcher(matcher),
  };
}

export interface IfInvocationInput {
  num?: number;
  firstOnly?: boolean;
}

export function IfInvocation(input?: IfInvocationInput): CriterionIr {
  const out: CriterionIr = { type: 'ifInvocation' };
  if (input?.num !== undefined) {
    out.num = input.num;
  }
  if (input?.firstOnly !== undefined) {
    out.firstOnly = input.firstOnly;
  }
  return out;
}

export interface IfExecOptions {
  timeoutMs?: number;
  expectExitCode?: number | 'zero' | 'non-zero';
}

export function IfExec(
  command: string[] | ShellTemplate,
  options?: IfExecOptions,
): CriterionIr {
  let expectExitCode: ExitCodeExpectationIr = { kind: 'zero' };
  if (options?.expectExitCode === 'non-zero') {
    expectExitCode = { kind: 'nonZero' };
  } else if (typeof options?.expectExitCode === 'number') {
    expectExitCode = { kind: 'exact', code: options.expectExitCode };
  }

  const out: CriterionIr = {
    type: 'ifExec',
    argv: toArgv(command),
    expectExitCode,
  };
  if (options?.timeoutMs !== undefined) {
    out.timeoutMs = options.timeoutMs;
  }
  return out;
}

export const Actions = {
  Allow(reason?: string): ActionIr {
    return reason === undefined ? { type: 'allow' } : { type: 'allow', reason };
  },
  Deny(reason: string): ActionIr {
    return { type: 'deny', reason };
  },
  Ask(reason: string, options?: { fallback?: AskFallback }): ActionIr {
    return options?.fallback !== undefined
      ? { type: 'ask', reason, fallback: options.fallback }
      : { type: 'ask', reason };
  },
  Continue(reason: string): ActionIr {
    return { type: 'continue', reason };
  },
  Inject(message: string): ActionIr {
    return { type: 'inject', message };
  },
  Warn(message: string): ActionIr {
    return { type: 'warn', message };
  },
  Notify(message: string): ActionIr {
    return { type: 'notify', message };
  },
  Log(path: string): ActionIr {
    return { type: 'log', path };
  },
  ReplaceCommand(input: { find: RegExp | string; replace: string }): ActionIr {
    return {
      type: 'replaceCommand',
      find: toTextMatcher(input.find),
      replace: input.replace,
    };
  },
  FindAndReplace(input: {
    file?: ContextToken | string;
    find: RegExp | string;
    replace: string;
  }): ActionIr {
    const out: ActionIr = {
      type: 'findAndReplace',
      find: toTextMatcher(input.find),
      replace: input.replace,
    };
    if (input.file !== undefined) {
      out.file = String(input.file);
    }
    return out;
  },
  Shell(
    command: ShellTemplate | string[],
    options?: { timeoutMs?: number },
  ): ActionIr {
    const out: ActionIr = {
      type: 'shell',
      argv: toArgv(command),
    };
    if (options?.timeoutMs !== undefined) {
      out.timeoutMs = options.timeoutMs;
    }
    return out;
  },
  Exec(
    command: string[] | ShellTemplate,
    options?: { timeoutMs?: number },
  ): ActionIr {
    const out: ActionIr = {
      type: 'exec',
      argv: toArgv(command),
    };
    if (options?.timeoutMs !== undefined) {
      out.timeoutMs = options.timeoutMs;
    }
    return out;
  },
} as const;

export interface RuleInput {
  id: string;
  enabled?: boolean;
  criterion: CriterionIr;
  action: ActionIr;
}

export function Rule(input: RuleInput): RuleIr {
  return {
    id: input.id,
    enabled: input.enabled ?? true,
    criterion: input.criterion,
    action: input.action,
  };
}

export interface RulesConfigInput {
  onError?: OnErrorPolicy;
  stop?: StopConfigIr;
  SessionStart?: RuleIr[];
  PreInvocation?: RuleIr[];
  BeforeTool?: RuleIr[];
  AfterTool?: RuleIr[];
  PostInvocation?: RuleIr[];
  BeforeStop?: RuleIr[];
}

export function rules(config: RulesConfigInput): PolicyIr {
  const out: PolicyIr = {
    version: IR_VERSION,
    onError: config.onError ?? 'fail-closed',
    SessionStart: config.SessionStart ?? [],
    PreInvocation: config.PreInvocation ?? [],
    BeforeTool: config.BeforeTool ?? [],
    AfterTool: config.AfterTool ?? [],
    PostInvocation: config.PostInvocation ?? [],
    BeforeStop: config.BeforeStop ?? [],
  };
  if (config.stop !== undefined) {
    out.stop = config.stop;
  }
  return out;
}
