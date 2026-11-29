// A minimal actor with a mesh, an editable property and a Blueprint-callable
// function. UNTESTED HERE: written against UE 5.4; Unreal wasn't available
// to build it. Rename MYGAME_API to your module's API macro.
#pragma once

#include "CoreMinimal.h"
#include "GameFramework/Actor.h"
#include "MyActor.generated.h"

class UStaticMeshComponent;

UCLASS()
class MYGAME_API AMyActor : public AActor
{
	GENERATED_BODY()

public:
	AMyActor();

	/** Degrees per second it turns at. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "Spin", meta = (ClampMin = "0"))
	float DegreesPerSecond = 45.f;

	/** Start or stop turning. */
	UFUNCTION(BlueprintCallable, Category = "Spin")
	void SetSpinning(bool bInSpinning);

protected:
	virtual void Tick(float DeltaSeconds) override;

	UPROPERTY(VisibleAnywhere, BlueprintReadOnly, Category = "Spin")
	TObjectPtr<UStaticMeshComponent> Mesh;

private:
	bool bSpinning = true;
};
