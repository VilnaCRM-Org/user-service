<?php

declare(strict_types=1);

namespace App\Tests\Integration\Auth;

use App\Tests\Shared\Auth\Support\ControllableCommandBus;
use App\User\Application\Command\DeleteUserCommand;

final class PasskeyUserDeletionIntegrationTest extends PasskeyWebauthnRestTestCase
{
    public function testDeletingUserRemovesItsPasskeys(): void
    {
        $user = $this->createUser();
        $authenticator = $this->createAuthenticator();
        $this->registerPasskey($user, $authenticator, 1);
        $this->requireStoredCredential($authenticator->credentialId());

        $this->deleteUser($user->getId());

        $this->assertNull($this->findStoredCredential($authenticator->credentialId()));
    }

    public function testDeletingUserKeepsPasskeysOfOtherUsers(): void
    {
        $owner = $this->createUser();
        $other = $this->createUser();
        $ownerAuthenticator = $this->createAuthenticator();
        $otherAuthenticator = $this->createAuthenticator();
        $this->registerPasskey($owner, $ownerAuthenticator, 1);
        $this->registerPasskey($other, $otherAuthenticator, 1);

        $this->deleteUser($owner->getId());

        $this->assertNull($this->findStoredCredential($ownerAuthenticator->credentialId()));
        $this->requireStoredCredential($otherAuthenticator->credentialId());
    }

    private function deleteUser(string $userId): void
    {
        $user = $this->userRepository->findById($userId);
        $this->assertNotNull($user);

        $this->container->get(ControllableCommandBus::class)->dispatch(
            new DeleteUserCommand($user)
        );
        $this->documentManager->clear();
    }
}
