interface HeadingProps { letter: string; title: string }

export function Heading({ letter, title }: HeadingProps) {
  return <div className="sp-heading"><span className="sp-marker">{letter}</span>{title}</div>
}
