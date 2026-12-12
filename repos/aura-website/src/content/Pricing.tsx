interface Plan {
  name: string
  price: string
  text: string
}

// The plan names and prices are zpay's plan table (cypher-asi/zpay, z-billing-core).
const PLANS: readonly Plan[] = [
  { name: 'Mortal', price: 'Free', text: 'Local models and your own sign-ins.' },
  { name: 'Pro', price: '$20/mo', text: 'Cloud models billed in Z credits.' },
  { name: 'Crusader', price: '$60/mo', text: 'More credits for bigger swarms.' },
  { name: 'Sage', price: '$200/mo', text: 'The most credits, for teams running all day.' },
]

/** PRICING: the billing service's plans. */
export function Pricing() {
  return (
    <>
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
