<?php

declare(strict_types=1);

namespace App\Tests\Integration\User;

use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\User\Domain\Entity\User;
use App\User\Domain\Factory\UserFactoryInterface;
use Symfony\Component\Security\Core\Authentication\Token\Storage\TokenStorageInterface;
use Symfony\Component\Security\Core\Authentication\Token\UsernamePasswordToken;
use Symfony\Component\Security\Core\User\UserInterface as SecurityUserInterface;
use Symfony\Component\Serializer\Exception\ExceptionInterface;
use Symfony\Component\Serializer\Normalizer\DenormalizerInterface;
use Symfony\Component\Serializer\Normalizer\NormalizerInterface;

final class UserTwoFactorEnabledVisibilityTest extends UserIntegrationTestCase
{
    public function testAnonymousNormalizationOmitsTwoFactorEnabled(): void
    {
        $normalized = $this->normalizeUserForOutput($this->createUnsavedUser());

        $this->assertArrayNotHasKey('twoFactorEnabled', $normalized);
        $this->assertArrayHasKey('email', $normalized);
    }

    public function testAuthenticatedDenormalizationDoesNotEvaluateSecurityOnNullObject(): void
    {
        $this->container->get(TokenStorageInterface::class)->setToken(
            new UsernamePasswordToken($this->createPrincipal(), 'main', ['ROLE_USER'])
        );

        try {
            $this->container->get(DenormalizerInterface::class)->denormalize(
                [],
                User::class,
                'json',
                ['resource_class' => User::class, 'api_denormalize' => true]
            );
        } catch (ExceptionInterface) {
            // Missing constructor arguments are expected; the security
            // expression must not have failed before that point.
        }

        $this->addToAssertionCount(1);
    }

    private function createPrincipal(): SecurityUserInterface
    {
        return new class() implements SecurityUserInterface {
            /** @return list<string> */
            #[\Override]
            public function getRoles(): array
            {
                return ['ROLE_USER'];
            }

            #[\Override]
            public function eraseCredentials(): void
            {
            }

            #[\Override]
            public function getUserIdentifier(): string
            {
                return 'principal';
            }

            public function getId(): string
            {
                return 'principal-id';
            }
        };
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
