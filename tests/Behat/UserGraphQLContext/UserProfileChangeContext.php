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
use PHPUnit\Framework\Assert;

/**
 * Steps for profile changes that need no current password, the first-password
 * mutation of social-only accounts and the confirmed e-mail switch (#518).
 */
final class UserProfileChangeContext implements Context
{
    private const GRAPHQL_ID_PREFIX = '/api/users/';
    private const TOTP_SECRET = 'JBSWY3DPEHPK3PXP';

    /** @var array<string, string> */
    private array $rememberedHashes = [];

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
     * @Given the password hash of user with id :id is remembered
     */
    public function rememberPasswordHash(string $id): void
    {
        $this->rememberedHashes[$id] = $this->requireUser($id)->getPassword();
    }

    /**
     * @Then the password hash of user with id :id should be unchanged
     */
    public function passwordHashShouldBeUnchanged(string $id): void
    {
        Assert::assertArrayHasKey($id, $this->rememberedHashes, 'The hash was not remembered.');
        Assert::assertSame($this->rememberedHashes[$id], $this->requireUser($id)->getPassword());
    }

    /**
     * @Then user with id :id should have initials :initials
     */
    public function userShouldHaveInitials(string $id, string $initials): void
    {
        Assert::assertSame($initials, $this->requireUser($id)->getInitials());
    }

    /**
     * @Then user with id :id should have email :email
     */
    public function userShouldHaveEmail(string $id, string $email): void
    {
        Assert::assertSame($email, $this->requireUser($id)->getEmail());
    }

    /**
     * @Then user with id :id should have pending email :email
     */
    public function userShouldHavePendingEmail(string $id, string $email): void
    {
        Assert::assertSame($email, $this->requireUser($id)->getPendingEmail());
    }

    /**
     * @Then user with id :id should have no pending email
     */
    public function userShouldHaveNoPendingEmail(string $id): void
    {
        Assert::assertNull($this->requireUser($id)->getPendingEmail());
    }

    /**
     * @Then user with id :id should be confirmed
     */
    public function userShouldBeConfirmed(string $id): void
    {
        Assert::assertTrue($this->requireUser($id)->isConfirmed());
    }

    /**
     * @Then user with id :id should have a known password
     */
    public function userShouldHaveKnownPassword(string $id): void
    {
        Assert::assertTrue($this->requireUser($id)->hasPassword());
    }

    /**
     * @Then user with id :id should have no known password
     */
    public function userShouldHaveNoKnownPassword(string $id): void
    {
        Assert::assertFalse($this->requireUser($id)->hasPassword());
    }

    /**
     * @Then the stored password of user with id :id should be :password
     */
    public function storedPasswordShouldMatch(string $id, string $password): void
    {
        $user = $this->requireUser($id);
        $hasher = $this->userManagement->hasherFactory->getPasswordHasher($user::class);

        Assert::assertTrue($hasher->verify($user->getPassword(), $password));
    }

    /**
     * @Then an email change request of user with id :id to :newEmail should exist
     */
    public function emailChangeRequestShouldExist(string $id, string $newEmail): void
    {
        $request = $this->emailChangeRequests->findByUserId($id);

        Assert::assertNotNull($request, 'No email change request was stored.');
        Assert::assertSame($newEmail, $request->getNewEmail());
        Assert::assertSame($this->requireUser($id)->getEmail(), $request->getOldEmail());
    }

    /**
     * @Then no email change request of user with id :id should exist
     */
    public function noEmailChangeRequestShouldExist(string $id): void
    {
        Assert::assertNull($this->emailChangeRequests->findByUserId($id));
    }

    /**
     * @Then the GraphQL response should mention :text
     */
    public function responseShouldMention(string $text): void
    {
        Assert::assertStringContainsString($text, (string) $this->state->getResponse()->getContent());
    }

    /**
     * @Then query response user :field should be :value
     */
    public function queryResponseUserFieldShouldBe(string $field, string $value): void
    {
        $data = json_decode((string) $this->state->getResponse()->getContent(), true);
        Assert::assertIsArray($data);
        $node = $data['data'][$this->state->getQueryName()] ?? null;
        Assert::assertIsArray($node);
        Assert::assertArrayHasKey($field, $node);
        $actual = $node[$field];

        Assert::assertSame($value, is_bool($actual) ? ($actual ? 'true' : 'false') : (string) $actual);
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
    private function prepare(string $mutationName, array $fields, ?array $responseFields = null): void
    {
        $input = new GenericUserGraphQLMutationInput($fields);
        $this->state->setQueryName($mutationName);
        $this->state->setGraphQLInput($input);

        $responseFields ??= $this->state->getResponseContent() ?: ['id'];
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
