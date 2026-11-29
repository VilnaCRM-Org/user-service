<?php

declare(strict_types=1);

namespace App\Tests\Behat\UserGraphQLContext;

use App\Tests\Behat\UserContext\UserContextUserManagementServices;
use App\Tests\Behat\UserGraphQLContext\Input\GenericUserGraphQLMutationInput;
use App\User\Domain\Entity\User;
use App\User\Domain\Factory\EmailChangeRequestFactoryInterface;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use Behat\Behat\Context\Context;
use Doctrine\ODM\MongoDB\DocumentManager;
use GraphQL\RequestBuilder\Argument;
use GraphQL\RequestBuilder\RootType;
use GraphQL\RequestBuilder\Type;
use OTPHP\TOTP;

/**
 * Steps for profile changes that need no current password, the first-password
 * mutation of social-only accounts and the confirmed e-mail switch (#518).
 */
final class UserProfileChangeContext implements Context
{
    private const GRAPHQL_ID_PREFIX = '/api/users/';
    private const TOTP_SECRET = 'JBSWY3DPEHPK3PXP';

    public function __construct(
        private readonly UserGraphQLState $state,
        private readonly UserGraphQLRequestExecutor $requestExecutor,
        private readonly UserContextUserManagementServices $userManagement,
        private readonly EmailChangeRequestRepositoryInterface $emailChangeRequests,
        private readonly EmailChangeRequestFactoryInterface $emailChangeRequestFactory,
        private readonly DocumentManager $documentManager,
    ) {
    }

    /**
     * @Given updating user with id :id to new initials :initials without password
     */
    public function updatingInitialsWithoutPassword(string $id, string $initials): void
    {
        $this->prepare('updateUser', [
            'id' => self::GRAPHQL_ID_PREFIX . $id,
            'initials' => $initials,
        ]);
    }

    /**
     * @Given updating user with id :id to new email :email without password
     */
    public function updatingEmailWithoutPassword(string $id, string $email): void
    {
        $this->prepare('updateUser', [
            'id' => self::GRAPHQL_ID_PREFIX . $id,
            'email' => $email,
        ]);
    }

    /**
     * @Given updating user with id :id to new email :email with a valid two-factor code
     */
    public function updatingEmailWithTwoFactorCode(string $id, string $email): void
    {
        $this->prepare('updateUser', [
            'id' => self::GRAPHQL_ID_PREFIX . $id,
            'email' => $email,
            'twoFactorCode' => TOTP::create(self::TOTP_SECRET)->now(),
        ]);
    }

    /**
     * @Given updating user with id :id to new password :newPassword without password
     */
    public function updatingPasswordWithoutPassword(string $id, string $newPassword): void
    {
        $this->prepare('updateUser', [
            'id' => self::GRAPHQL_ID_PREFIX . $id,
            'newPassword' => $newPassword,
        ]);
    }

    /**
     * @Given updating user with id :id and password :password to new password :newPassword with initials :initials
     */
    public function updatingPasswordAndInitials(
        string $id,
        string $password,
        string $newPassword,
        string $initials
    ): void {
        $this->prepare('updateUser', [
            'id' => self::GRAPHQL_ID_PREFIX . $id,
            'password' => $password,
            'newPassword' => $newPassword,
            'initials' => $initials,
        ]);
    }

    /**
     * @Given setting password :newPassword for user with id :id
     */
    public function settingPassword(string $newPassword, string $id): void
    {
        $this->prepare('setPasswordUser', [
            'id' => self::GRAPHQL_ID_PREFIX . $id,
            'newPassword' => $newPassword,
        ]);
    }

    /**
     * @Given setting password :newPassword for user with id :id with a valid two-factor code
     */
    public function settingPasswordWithTwoFactorCode(string $newPassword, string $id): void
    {
        $this->prepare('setPasswordUser', [
            'id' => self::GRAPHQL_ID_PREFIX . $id,
            'newPassword' => $newPassword,
            'twoFactorCode' => TOTP::create(self::TOTP_SECRET)->now(),
        ]);
    }

    /**
     * @Given confirming email change with token :token via graphQL
     */
    public function confirmingEmailChange(string $token): void
    {
        $this->prepare('confirmEmailChangeUser', ['token' => $token], ['id']);
    }

    /**
     * @Given cancelling email change with token :token via graphQL
     */
    public function cancellingEmailChange(string $token): void
    {
        $this->prepare('cancelEmailChangeUser', ['token' => $token], ['id']);
    }

    /**
     * @Given user with id :id exists without a known password
     */
    public function userExistsWithoutKnownPassword(string $id): void
    {
        $this->documentManager->clear();
        $user = $this->userManagement->userRepository->find($id);
        if (!$user instanceof User) {
            $user = $this->userManagement->userFactory->create(
                'social-' . $id . '@example.com',
                'So',
                bin2hex(random_bytes(32)),
                $this->userManagement->transformer->transformFromString($id)
            );
        }

        $user->markPasswordAsUnknown();
        $user->setConfirmed(true);
        $this->userManagement->userRepository->save($user);
    }

    /**
     * @Given user with id :id has a pending email change to :newEmail with confirmation token :confirm and cancellation token :cancel
     */
    public function userHasPendingEmailChange(
        string $id,
        string $newEmail,
        string $confirm,
        string $cancel
    ): void {
        $user = $this->requireUser($id);
        $user->setPendingEmail($newEmail);
        $this->userManagement->userRepository->save($user);
        $this->emailChangeRequests->save($this->emailChangeRequestFactory->create(
            $confirm,
            $cancel,
            $user->getId(),
            $user->getEmail(),
            $newEmail
        ));
    }

    /**
     * @When I execute GraphQL mutation setPasswordUser for user :id
     */
    public function executeSetPasswordFor(string $id): void
    {
        $this->prepare('setPasswordUser', [
            'id' => self::GRAPHQL_ID_PREFIX . $id,
            'newPassword' => 'passWORD2',
        ], ['id']);
        $this->requestExecutor->sendCurrentQuery();
    }

    /**
     * @param array<string, string|null> $fields
     * @param array<string>|null $responseFields
     */
    private function prepare(
        string $mutationName,
        array $fields,
        ?array $responseFields = null
    ): void {
        $input = new GenericUserGraphQLMutationInput($fields);
        $this->state->setQueryName($mutationName);
        $this->state->setGraphQLInput($input);

        $stored = $this->state->getResponseContent();
        $responseFields ??= $stored === [] || $stored === null ? ['id'] : $stored;
        $mutation = (string) (new RootType($mutationName))->addArgument(
            new Argument('input', $input->toGraphQLArguments())
        )->addSubType((new Type('user'))->addSubTypes($responseFields));

        $this->state->setQuery('mutation' . $mutation);
    }

    private function requireUser(string $id): User
    {
        // The web server wrote the change in another process: drop the
        // identity map so the document is read from the database again.
        $this->documentManager->clear();
        $user = $this->userManagement->userRepository->find($id);
        if (!$user instanceof User) {
            throw new \RuntimeException(sprintf('User with id %s was not found.', $id));
        }

        return $user;
    }
}
