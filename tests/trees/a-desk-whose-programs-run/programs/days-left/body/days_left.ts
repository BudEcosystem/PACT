// The body contract (`pact_adapters.programs`): the default export is called
// once with `inputs`, keyed by the program's `takes:` names; what it returns is
// the answer.
interface Inputs {
  readonly days: number
}

export default function daysLeft(inputs: Inputs): { verdict: 'inside' | 'outside'; 'days-left': number } {
  const left = 30 - inputs.days
  return { verdict: inputs.days >= 0 && left >= 0 ? 'inside' : 'outside', 'days-left': Math.max(0, left) }
}
