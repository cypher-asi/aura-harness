// UNTESTED HERE: written against UE 5.4; Unreal wasn't available to build it.
#include "MyActor.h"

#include "Components/StaticMeshComponent.h"

AMyActor::AMyActor()
{
	PrimaryActorTick.bCanEverTick = true;
	Mesh = CreateDefaultSubobject<UStaticMeshComponent>(TEXT("Mesh"));
	SetRootComponent(Mesh);
}

void AMyActor::SetSpinning(bool bInSpinning)
{
	bSpinning = bInSpinning;
	SetActorTickEnabled(bSpinning);
}

void AMyActor::Tick(float DeltaSeconds)
{
	Super::Tick(DeltaSeconds);
	if (bSpinning)
	{
		AddActorLocalRotation(FRotator(0.f, DegreesPerSecond * DeltaSeconds, 0.f));
	}
}
