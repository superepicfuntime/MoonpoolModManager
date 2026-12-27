export function horizontalScrollState(width: number, content: number, position: number) {
  const maximum = Math.max(0, content - width)
  const current = Math.max(0, Math.min(position, maximum))
  return {
    overflow: maximum > 1,
    left: current > 1,
    right: current < maximum - 1,
  }
}
