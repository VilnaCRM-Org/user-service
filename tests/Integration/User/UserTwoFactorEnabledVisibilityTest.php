<?php

declare(strict_types=1);

namespace App\Tests\Integration\User;

use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\User\Domain\Entity\User;
use App\User\Domain\Factory\UserFactoryInterface;
use Symfony\Component\Serializer\Normalizer\NormalizerInterface;

final class UserTwoFactorEnabledVisibilityTest extends UserIntegrationTestCase
{
    public function testAnonymousNormalizationOmitsTwoFactorEnabled(): void
    {
        $normalized = $this->normalizeUserForOutput($this->createUnsavedUser());

        $this->assertArrayNotHasKey('twoFactorEnabled', $normalized);
        $this->assertArrayHasKey('email', $normalized);
    }

    /**
     * @return array<string, bool|string|null>
     */
    private function normalizeUserForOutput(User $user): array
    {
        return $this->container
            ->get(NormalizerInterface::class)
            ->normalize($user, 'json', [
                'resource_class' => User::class,
                'groups' => ['output'],
            ]);
    }

    private function createUnsavedUser(): User
    {
        $user = $this->container->get(UserFactoryInterface::class)->create(
            $this->faker->unique()->safeEmail(),
            $this->faker->name(),
            $this->faker->sha256(),
            $this->container->get(UuidTransformer::class)
                ->transformFromString($this->faker->uuid())
        );
        $this->assertInstanceOf(User::class, $user);

        return $user;
    }
}
