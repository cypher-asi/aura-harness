import { Draft } from '../components/Draft'

interface Plan {
  name: string
  price: string
  text: string
}

// The plan names and prices are z-billing's plan table
// (repos/z-billing, docs/monorepo.md 10.7b); what each plan includes is
// a guess until the product says.
const PLANS: readonly Plan[] = [
  { name: 'Mortal', price: 'Free', text: 'Local models and your own sign-ins.' },
  { name: 'Pro', price: '$20/mo', text: 'Cloud models billed in Z credits.' },
  { name: 'Crusader', price: '$60/mo', text: 'More credits for bigger swarms.' },
  { name: 'Sage', price: '$200/mo', text: 'The most credits, for teams running all day.' },
]

/** PRICING: a placeholder from the billing service's plans. */
export function Pricing() {
  return (
    <>
      <Draft>
        Placeholder. Plan names and prices come from the billing service&apos;s plan table; what
        each plan includes is a guess. Not a price list yet.
      </Draft>
      <p>
        The harness is free and open source. Running it on a local model, or on models you already
        pay for, costs nothing more. Cloud models through Aura are paid in Z credits (one credit is
        one cent).
      </p>
      <div className="plans">
        {PLANS.map((plan) => (
          <div className="plan" key={plan.name}>
            <div className="plan__head">
              <h3>{plan.name}</h3>
              <span className="plan__price">{plan.price}</span>
            </div>
            <p>{plan.text}</p>
          </div>
        ))}
      </div>
    </>
  )
}
