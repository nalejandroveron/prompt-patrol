export const IR_VERSION = 1 as const;

export type AgentName = 'claude' | 'codex' | 'antigravity' | 'opencode';
export type OnErrorPolicy = 'fail-closed' | 'fail-open';
export type AskFallback = 'deny' | 'warn' | 'allow';

export type ContextToken = string & { readonly __ppContextToken?: unique symbol };

export type TextMatcherIr =
  | { kind: 'regex'; pattern: string; flags: string }
  | { kind: 'literal'; value: string };

export type PathMatcherIr =
  | { kind: 'globs'; patterns: string[] }
  | { kind: 'regex'; pattern: string; flags: string };

export type ToolRefIr =
  | { kind: 'shell' }
  | { kind: 'fileRead' }
  | { kind: 'fileWrite' }
  | { kind: 'fileEdit' }
  | { kind: 'any' }
  | { kind: 'mcp'; server: string; tool?: string }
  | { kind: 'raw'; name: string };

export type ExitCodeExpectationIr =
  | { kind: 'zero' }
  | { kind: 'nonZero' }
  | { kind: 'exact'; code: number };

export type CriterionIr =
  | { type: 'always' }
  | { type: 'and'; criteria: CriterionIr[] }
  | { type: 'or'; criteria: CriterionIr[] }
  | { type: 'not'; criterion: CriterionIr }
  | {
      type: 'ifTool';
      tools: ToolRefIr[];
      command?: TextMatcherIr;
      path?: PathMatcherIr;
      content?: TextMatcherIr;
    }
  | { type: 'ifGitBranch'; matcher: TextMatcherIr }
  | {
      type: 'ifGitDiff';
      files?: PathMatcherIr;
      addedLines?: TextMatcherIr;
      removedLines?: TextMatcherIr;
      hasChanges?: boolean;
    }
  | { type: 'ifAgent'; agents: AgentName[] }
  | { type: 'ifPrompt'; matcher: TextMatcherIr }
  | { type: 'ifInvocation'; num?: number; firstOnly?: boolean }
  | {
      type: 'ifExec';
      argv: string[];
      timeoutMs?: number;
      expectExitCode: ExitCodeExpectationIr;
    };

export type ActionIr =
  | { type: 'allow'; reason?: string }
  | { type: 'deny'; reason: string }
  | { type: 'ask'; reason: string; fallback?: AskFallback }
  | { type: 'continue'; reason: string }
  | { type: 'inject'; message: string }
  | { type: 'warn'; message: string }
  | { type: 'notify'; message: string }
  | { type: 'log'; path: string }
  | { type: 'replaceCommand'; find: TextMatcherIr; replace: string }
  | { type: 'findAndReplace'; file?: string; find: TextMatcherIr; replace: string }
  | { type: 'shell'; argv: string[]; timeoutMs?: number }
  | { type: 'exec'; argv: string[]; timeoutMs?: number };

export interface RuleIr {
  id: string;
  enabled: boolean;
  criterion: CriterionIr;
  action: ActionIr;
}

export interface StopConfigIr {
  maxRetries: number;
  onMaxRetries?: ActionIr;
}

export interface PolicyIr {
  $schema?: string;
  version: typeof IR_VERSION;
  onError: OnErrorPolicy;
  stop?: StopConfigIr;
  SessionStart: RuleIr[];
  PreInvocation: RuleIr[];
  BeforeTool: RuleIr[];
  AfterTool: RuleIr[];
  PostInvocation: RuleIr[];
  BeforeStop: RuleIr[];
}

export interface ShellTemplate {
  readonly __ppShellTemplate: true;
  readonly argv: string[];
}
